//! Integration tests for `fleet release`, `fleet pre-release`, `fleet version`
//! (v2 + legacy no-arg compat), and `fleet build` through the real binary.
#![cfg(feature = "release")]

use std::process::{Command, Output};

fn fleet(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_fleet"))
        .args(args)
        .output()
        .expect("spawn fleet binary")
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn version_no_args_preserves_legacy_derived_version_line() {
    let out = fleet(&["version"]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    let body = stdout(&out);
    assert!(
        body.contains("Derived version:"),
        "missing Derived version line: {body}"
    );
}

#[test]
fn help_flags_exit_zero_for_all_release_builtins() {
    for args in [
        &["release", "--help"][..],
        &["pre-release", "--help"][..],
        &["version", "--help"][..],
        &["build", "--help"][..],
    ] {
        let out = fleet(args);
        assert_eq!(
            out.status.code(),
            Some(0),
            "args={args:?} stderr={}",
            stderr(&out)
        );
    }
}

#[test]
fn strict_argument_contract_rejects_bad_invocations_exit_2() {
    let bad_cases: &[&[&str]] = &[
        &["release", "--bogus"],
        &["release", "--unit"],
        &["release", "--unit=pm", "--sha"],
        &[
            "release",
            "--from",
            "repo/v0.1.0-dev.1+x",
            "--evidence",
            "ev.json",
        ],
        &["release", "records", "--source", "magic"],
        &["release", "attempt", "--unit", "pm", "--sha", "abc"],
        &["release", "audit", "--bogus"],
        &["pre-release", "--no-latest"],
        &["pre-release", "--from", "repo/v0.1.0-dev.1+x"],
        &["version", "--unknown"],
        &["version", "--class", "feature"],
        &["build"],
        &["build", "--unit", "fleet", "--commit", "--dirty"],
        &["build", "--unit", "fleet", "--bogus"],
    ];
    for args in bad_cases {
        let out = fleet(args);
        assert_eq!(
            out.status.code(),
            Some(2),
            "expected exit 2 for {args:?}, got {:?} stderr={}",
            out.status.code(),
            stderr(&out)
        );
    }
}
