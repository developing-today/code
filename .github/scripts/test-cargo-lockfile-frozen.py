#!/usr/bin/env python3
"""Offline contract test for check-cargo-lockfiles-frozen.sh.

Oracle: a matching local-path workspace passes without changing Cargo.lock;
a manifest-only dependency addition fails while leaving the lock untouched;
only an explicit cargo generate-lockfile updates it.

Usage: python3 -I .github/scripts/test-cargo-lockfile-frozen.py
Arguments: none.
"""

from __future__ import annotations

import os
from pathlib import Path
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]
CHECK = ROOT / ".github/scripts/check-cargo-lockfiles-frozen.py"


def run(
    command: list[str], *, env: dict[str, str], cwd: Path = ROOT
) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        command, cwd=cwd, env=env, text=True, capture_output=True, check=False
    )


def write_crate(root: Path, name: str, dependencies: str = "") -> None:
    crate = root / name
    (crate / "src").mkdir(parents=True, exist_ok=True)
    (crate / "Cargo.toml").write_text(
        "[package]\n"
        f'name = "{name}"\n'
        'version = "0.1.0"\n'
        'edition = "2021"\n'
        "\n[dependencies]\n"
        f"{dependencies}"
    )
    (crate / "src/lib.rs").write_text("pub fn marker() {}\n")


def main() -> int:
    if len(sys.argv) != 1:
        print(
            "Usage: test-cargo-lockfile-frozen.py (takes no arguments)", file=sys.stderr
        )
        return 2

    env = {**os.environ, "CARGO_NET_OFFLINE": "true"}
    with tempfile.TemporaryDirectory(prefix="cargo-lock-frozen-") as temp:
        root = Path(temp)
        write_crate(root, "app", 'first = { path = "../first" }\n')
        write_crate(root, "first")
        (root / "Cargo.toml").write_text(
            '[workspace]\nmembers = ["app", "first", "second"]\nresolver = "2"\n'
        )
        write_crate(root, "second")
        manifest = root / "Cargo.toml"

        generated = run(
            [
                "cargo",
                "generate-lockfile",
                "--offline",
                "--manifest-path",
                str(manifest),
            ],
            env=env,
        )
        if generated.returncode != 0:
            print(generated.stdout, end="")
            print(generated.stderr, end="", file=sys.stderr)
            print("FAIL: could not create the local-path fixture lock", file=sys.stderr)
            return 1

        lock = root / "Cargo.lock"
        before = lock.read_bytes()
        passed = run(
            [sys.executable, "-I", str(CHECK), "--manifest-path", str(manifest)],
            env=env,
        )
        if passed.returncode != 0:
            print(passed.stdout, end="")
            print(passed.stderr, end="", file=sys.stderr)
            print("FAIL: a matching lock should pass in offline mode", file=sys.stderr)
            return 1
        if lock.read_bytes() != before:
            print(
                "FAIL: the frozen check modified a matching Cargo.lock", file=sys.stderr
            )
            return 1

        app_manifest = root / "app/Cargo.toml"
        app_manifest.write_text(
            app_manifest.read_text() + 'second = { path = "../second" }\n'
        )
        drift = run(
            [sys.executable, "-I", str(CHECK), "--manifest-path", str(manifest)],
            env=env,
        )
        if drift.returncode == 0:
            print("FAIL: manifest drift should fail the frozen check", file=sys.stderr)
            return 1
        if "stale" not in (drift.stdout + drift.stderr).lower():
            print(drift.stdout, end="")
            print(drift.stderr, end="", file=sys.stderr)
            print("FAIL: drift failure should identify the stale lock", file=sys.stderr)
            return 1
        if lock.read_bytes() != before:
            print("FAIL: a failed frozen check modified Cargo.lock", file=sys.stderr)
            return 1

        updated = run(
            [
                "cargo",
                "generate-lockfile",
                "--offline",
                "--manifest-path",
                str(manifest),
            ],
            env=env,
        )
        if updated.returncode != 0:
            print(updated.stdout, end="")
            print(updated.stderr, end="", file=sys.stderr)
            print(
                "FAIL: explicit offline lockfile update should succeed", file=sys.stderr
            )
            return 1
        after_update = lock.read_bytes()
        if after_update == before:
            print(
                "FAIL: intentional manifest update did not change Cargo.lock",
                file=sys.stderr,
            )
            return 1
        verified = run(
            [sys.executable, "-I", str(CHECK), "--manifest-path", str(manifest)],
            env=env,
        )
        if verified.returncode != 0:
            print(verified.stdout, end="")
            print(verified.stderr, end="", file=sys.stderr)
            print("FAIL: intentionally updated lock should pass", file=sys.stderr)
            return 1
        if lock.read_bytes() != after_update:
            print(
                "FAIL: the frozen check modified Cargo.lock after the explicit update",
                file=sys.stderr,
            )
            return 1

        fake_bin = root / "fake-bin"
        fake_bin.mkdir()
        marker = root / "cargo-was-run"
        fake_cargo = fake_bin / "cargo"
        fake_cargo.write_text(f"#!/bin/sh\ntouch {marker}\n")
        fake_cargo.chmod(0o755)
        invalid_env = {**env, "PATH": str(fake_bin)}
        invalid = run(
            [
                sys.executable,
                "-I",
                str(CHECK),
                "--manifest-path",
                str(manifest),
                "--no-deps",
            ],
            env=invalid_env,
        )
        if invalid.returncode != 2 or marker.exists():
            print(
                "FAIL: undeclared arguments must be rejected before invoking cargo",
                file=sys.stderr,
            )
            return 1

    print(
        "test-cargo-lockfile-frozen: OK (offline drift failure; no frozen lock mutation)"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
