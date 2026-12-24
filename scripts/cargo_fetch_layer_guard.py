#!/usr/bin/env python3
"""Guard for cargo fetch --locked layer caching before --frozen builds (#25870).

A container/CI plan is a dict:
  {"steps": [command, ...], "cache_key_inputs": [...], "cargo_home": path}
Findings are returned as strings; an empty list means the plan follows the
standard: warm $CARGO_HOME with `cargo fetch --locked` (target-scoped when
the build is), key the cache layer on Cargo.lock, then compile offline with
--frozen so the warmed layer is actually what gets used.
"""

import shlex
import sys


def _tokens(cmd):
    try:
        return shlex.split(cmd)
    except ValueError:
        return []


def _is_cargo(tokens, verb):
    return len(tokens) >= 2 and tokens[0] == "cargo" and tokens[1] == verb


def _flag_value(tokens, flag):
    for i, tok in enumerate(tokens):
        if tok == flag and i + 1 < len(tokens):
            return tokens[i + 1]
        if tok.startswith(flag + "="):
            return tok.split("=", 1)[1]
    return None


BUILD_VERBS = ("build", "check", "test", "clippy", "doc")


def audit_plan(plan):
    findings = []
    steps = plan.get("steps") or []
    parsed = [_tokens(s) for s in steps]
    fetch_idx = [i for i, t in enumerate(parsed) if _is_cargo(t, "fetch")]
    build_idx = [
        i
        for i, t in enumerate(parsed)
        if len(t) >= 2 and t[0] == "cargo" and t[1] in BUILD_VERBS
    ]

    if any(_is_cargo(t, "update") for t in parsed):
        findings.append(
            "cargo update mutates Cargo.lock; fetch/build layers must stay --locked/--frozen"
        )
    if build_idx and not fetch_idx:
        findings.append("no cargo fetch step warms $CARGO_HOME before the build")
    for i in fetch_idx:
        if "--locked" not in parsed[i]:
            findings.append(
                "cargo fetch without --locked may resolve a different graph than Cargo.lock"
            )
    for i in build_idx:
        if "--frozen" not in parsed[i] and "--offline" not in parsed[i]:
            findings.append(
                "build step without --frozen/--offline can bypass the warmed fetch layer"
            )
        if fetch_idx and min(fetch_idx) > i:
            findings.append("cargo fetch runs after the build step it is meant to warm")
        build_target = _flag_value(parsed[i], "--target")
        if build_target and fetch_idx:
            fetch_targets = {_flag_value(parsed[j], "--target") for j in fetch_idx}
            if build_target not in fetch_targets:
                findings.append(
                    f"build --target {build_target} has no matching cargo fetch --target layer"
                )
    key_inputs = plan.get("cache_key_inputs") or []
    if fetch_idx and not any("Cargo.lock" in str(k) for k in key_inputs):
        findings.append(
            "fetch cache layer key does not include Cargo.lock; stale layers survive lock changes"
        )
    if fetch_idx and not plan.get("cargo_home"):
        findings.append(
            "cargo_home is not declared; the warmed layer location is implicit"
        )
    return findings


def self_check():
    good = {
        "steps": [
            "cargo fetch --locked --target x86_64-unknown-linux-gnu",
            "cargo build --frozen --target x86_64-unknown-linux-gnu",
        ],
        "cache_key_inputs": ["Cargo.lock", "rust-toolchain.toml"],
        "cargo_home": "/usr/local/cargo",
    }
    assert audit_plan(good) == [], audit_plan(good)
    bad = {"steps": ["cargo build"], "cache_key_inputs": [], "cargo_home": None}
    assert len(audit_plan(bad)) >= 2
    print("cargo_fetch_layer_guard self-check ok")


if __name__ == "__main__":
    if "--self-check" in sys.argv:
        self_check()
    else:
        print(__doc__)
