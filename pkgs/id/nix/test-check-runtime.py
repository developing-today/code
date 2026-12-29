"""Compare the Linux runtime batches with Cargo on an offline fixture workspace."""

import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import unittest

SCRIPT = Path(__file__).with_name("check-runtime.py").resolve()


class RuntimeChecks(unittest.TestCase):
    def test_default_members_and_failures(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            host = subprocess.check_output(["rustc", "-vV"], text=True).split("host: ")[1].splitlines()[0]
            env = dict(os.environ, NIX_BUILD_TOP=tmp, NIX_BUILD_CORES="2", idCargoTarget=host,
                       idCheckDefaults="no", idCheckFeatures="live",
                       idCheckFlags=json.dumps(["--skip", "serve_tests"]))
            env.pop("CARGO_TARGET_DIR", None)

            def write(name, contents):
                path = root / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(contents, encoding="utf-8")

            write("Cargo.toml", """
[workspace]
members = ["a", "b", "outside"]
default-members = ["a", "b"]
resolver = "2"
[profile.ci-check]
inherits = "dev"
""")
            for name in ("a", "b", "outside"):
                write(f"{name}/Cargo.toml", f"""
[package]
name = "{name}"
version = "0.1.0"
edition = "2021"
[features]
live = []
off = []
[[test]]
name = "gated"
required-features = ["off"]
""")
                write(f"{name}/src/lib.rs", f"""
/// ```
/// assert!(true);
/// ```
pub fn doc_{name}() {{}}
#[test] fn unit_{name}() {{}}
#[test] fn serve_tests() {{ panic!() }}
""")
                write(f"{name}/src/main.rs", f"fn main() {{}}\n#[test] fn bin_{name}() {{}}")
                write(f"{name}/tests/same.rs", f"#[test] fn same_{name}() {{}}")
                write(f"{name}/tests/gated.rs", "compile_error!(\"feature not enabled\");")
            write("outside/tests/other.rs", "compile_error!(\"outside default members\");")
            write("a/examples/demo.rs", "fn main() {}")
            write("a/tests/dir/main.rs", "#[test] fn directory_target() {}")
            for i in range(49):
                write(f"a/tests/case{i}.rs", f"#[test] fn batch_{i}() {{}}")

            def run(*args, success=True):
                result = subprocess.run(args, cwd=root, env=env, text=True,
                                        stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
                self.assertEqual(result.returncode == 0, success, result.stdout)
                return result.stdout

            run("cargo", "generate-lockfile", "--offline")
            normal = run("cargo", "test", "--locked", "--offline", "--profile", "ci-check",
                         "--target", host, "--no-default-features", "--features", "live",
                         "--", "--skip", "serve_tests")
            command = [sys.executable, "-I", str(SCRIPT)]
            batched = run(*command)
            self.assertIn("retired batch 2", batched)
            pattern = r"^test (.*) \.\.\. ok$"
            expected = re.findall(pattern, normal, re.MULTILINE)
            self.assertGreaterEqual(len(expected), 58)
            self.assertCountEqual(expected, re.findall(pattern, batched, re.MULTILINE))
            write("a/tests/dir/main.rs", "#[test] fn broken() { panic!() }")
            self.assertIn("test broken ... FAILED", run(*command, success=False))
            self.assertIn("usage:", run(*command, "--unexpected", success=False))


if __name__ == "__main__":
    unittest.main()
