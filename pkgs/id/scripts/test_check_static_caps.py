#!/usr/bin/env python3
"""Unit and regression tests for pkgs/id/scripts/check-static-caps.py (#3352, R2.05)."""

from __future__ import annotations

import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parent / "check-static-caps.py"
PKGS_ID = Path(__file__).resolve().parents[1]
ALLOWLIST = Path(__file__).resolve().parent / "static-caps-allowlist.json"


def run_checker(*args: str) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [sys.executable, "-I", str(SCRIPT), *args],
        capture_output=True,
        text=True,
        check=False,
    )


class CheckStaticCapsTest(unittest.TestCase):
    def test_cli_contract_rejects_invalid_args_with_exit_2(self) -> None:
        cases = [
            ("--bogus-flag",),
            ("--root",),
            ("--root=",),
            ("--catalog-root",),
            ("--catalog-root=",),
            ("--allowlist",),
            ("--allowlist=",),
            ("stray-positional",),
        ]
        for argv in cases:
            with self.subTest(argv=argv):
                res = run_checker(*argv)
                self.assertEqual(res.returncode, 2, f"expected exit 2 for {argv}, got {res.returncode}")
                self.assertIn("ERROR:", res.stderr)

        help_res = run_checker("--help")
        self.assertEqual(help_res.returncode, 0)
        self.assertIn("Usage: check-static-caps.py", help_res.stdout)

    def test_unregistered_cap_in_app_toml_permissions_fails_with_guidance(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "fake_root"
            app_dir = root / "apps" / "sample-app"
            app_dir.mkdir(parents=True)
            (app_dir / "app.toml").write_text(
                '[app]\nid = "sample-app"\n\n[platforms]\npermissions = ["graph.get", "media.put"]\n',
                encoding="utf-8",
            )
            res = run_checker("--root", str(root), "--catalog-root", str(PKGS_ID))
            self.assertEqual(res.returncode, 1)
            self.assertIn("Unregistered static capability 'media.put'", res.stdout)
            self.assertIn("apps/sample-app/app.toml", res.stdout)
            self.assertIn("Before adding a new capability:", res.stdout)
            self.assertIn("WANTS_PROTOCOL.md", res.stdout)
            self.assertIn("Security / scope / test aspects to cover:", res.stdout)

    def test_unregistered_cap_in_toml_wants_table_fails(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "fake_root"
            app_dir = root / "apps" / "wants-app"
            app_dir.mkdir(parents=True)
            (app_dir / "app.toml").write_text(
                '[app]\nid = "wants-app"\n\n[wants]\nsubscribe = ["time.tick:250", "secret.stream:100"]\n',
                encoding="utf-8",
            )
            res = run_checker("--root", str(root), "--catalog-root", str(PKGS_ID), "--json")
            self.assertEqual(res.returncode, 1)
            payload = json.loads(res.stdout)
            caps = {entry["cap"] for entry in payload["unregistered"]}
            self.assertEqual(caps, {"secret.stream"})

    def test_unregistered_cap_in_src_dir_is_scanned_and_fails(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "fake_root"
            src_dir = root / "src"
            src_dir.mkdir(parents=True)
            (src_dir / "device_bridge.rs").write_text(
                'fn f() { let _ = r#"{"cap":"unregistered.bridge"}"#; }\n',
                encoding="utf-8",
            )
            res = run_checker("--root", str(root), "--catalog-root", str(PKGS_ID), "--json")
            self.assertEqual(res.returncode, 1)
            payload = json.loads(res.stdout)
            self.assertEqual(payload["unregistered_count"], 1)
            self.assertEqual(payload["unregistered"][0]["cap"], "unregistered.bridge")
            self.assertEqual(payload["unregistered"][0]["locations"][0]["file"], "src/device_bridge.rs")

    def test_rust_match_request_cap_arms_extracted_without_body_false_positives(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "fake_root"
            crate_dir = root / "crates" / "demo" / "src"
            crate_dir.mkdir(parents=True)
            (crate_dir / "dispatch.rs").write_text(
                '''
fn dispatch(request: &Req) -> Result<&'static str, &'static str> {
    match request.cap.as_str() {
        "time.now" => Ok("body_literal_not_a_cap"),
        "graph.get" if request.mode == "guard_not_a_cap" => {
            let _ = "inside_block_not_a_cap";
            Ok("ok_body")
        }
        "chat.say" | "ghost.cap" => Err("err_not_a_cap"),
        _ => Err("unknown"),
    }
}
''',
                encoding="utf-8",
            )
            res = run_checker("--root", str(root), "--catalog-root", str(PKGS_ID), "--json")
            self.assertEqual(res.returncode, 1)
            payload = json.loads(res.stdout)
            caps = {entry["cap"] for entry in payload["unregistered"]}
            self.assertEqual(caps, {"ghost.cap"})

    def test_roccap_wants_json_issue_and_request_literals_extracted(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "fake_root"
            app_dir = root / "apps" / "roc-sample" / "core"
            app_dir.mkdir(parents=True)
            (app_dir / "App.roc").write_text(
                '''
wants = |m|
    RocCap.wants_json(["time.tick:500", "unreg.sub:100"], m.cap)

step = |s| {
    a = RocCap.issue(s, "unreg.issue")
    b = RocCap.request("r1", "unreg.req", {})
    c = RocCap.request("unreg.req2", {})
    (a, b, c)
}
''',
                encoding="utf-8",
            )
            res = run_checker("--root", str(root), "--catalog-root", str(PKGS_ID), "--json")
            self.assertEqual(res.returncode, 1)
            payload = json.loads(res.stdout)
            caps = {entry["cap"] for entry in payload["unregistered"]}
            self.assertEqual(caps, {"unreg.sub", "unreg.issue", "unreg.req", "unreg.req2"})

    def test_allowlisted_cap_outside_allowed_glob_fails_and_inside_passes(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            # 1. Production allowlisted fixture 'bogus' and 'world.read' MUST fail outside their file globs.
            bad_root = Path(tmp) / "other_root"
            app_dir = bad_root / "apps" / "intruder" / "game"
            app_dir.mkdir(parents=True)
            (app_dir / "Game.roc").write_text(
                'x = "{\\"cap\\":\\"bogus\\"}"\ny = "{\\"cap\\":\\"world.read\\"}"\nz = "{\\"cap\\":\\"a\\"}"\n',
                encoding="utf-8",
            )
            res = run_checker("--root", str(bad_root), "--catalog-root", str(PKGS_ID), "--json")
            self.assertEqual(res.returncode, 1)
            payload = json.loads(res.stdout)
            by_cap = {entry["cap"]: entry for entry in payload["unregistered"]}
            self.assertEqual(set(by_cap.keys()), {"a", "bogus", "world.read"})
            for cap in ("a", "bogus", "world.read"):
                self.assertTrue(by_cap[cap]["allowlist_scope_violation"])

            # 2. Custom allowlist passes when file matches its glob and fails when another file uses it.
            custom_allowlist = Path(tmp) / "allowlist.json"
            custom_allowlist.write_text(
                json.dumps(
                    {
                        "version": 2,
                        "entries": [
                            {
                                "cap": "fixture.only",
                                "reason": "Scoped negative test fixture.",
                                "files": ["apps/allowed/*.roc"],
                            }
                        ],
                    }
                ),
                encoding="utf-8",
            )
            ok_root = Path(tmp) / "scoped_root"
            (ok_root / "apps" / "allowed").mkdir(parents=True)
            (ok_root / "apps" / "allowed" / "Ok.roc").write_text(
                'x = "{\\"cap\\":\\"fixture.only\\"}"\n', encoding="utf-8"
            )
            ok_res = run_checker(
                "--root",
                str(ok_root),
                "--catalog-root",
                str(PKGS_ID),
                "--allowlist",
                str(custom_allowlist),
            )
            self.assertEqual(ok_res.returncode, 0, ok_res.stdout + ok_res.stderr)

            (ok_root / "apps" / "denied").mkdir(parents=True)
            (ok_root / "apps" / "denied" / "Bad.roc").write_text(
                'x = "{\\"cap\\":\\"fixture.only\\"}"\n', encoding="utf-8"
            )
            fail_res = run_checker(
                "--root",
                str(ok_root),
                "--catalog-root",
                str(PKGS_ID),
                "--allowlist",
                str(custom_allowlist),
            )
            self.assertEqual(fail_res.returncode, 1)
            self.assertIn("outside its allowed file globs", fail_res.stdout)
            self.assertIn("apps/denied/Bad.roc", fail_res.stdout)

    def test_malformed_or_global_wildcard_allowlist_rejected_with_exit_2(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "empty_root"
            root.mkdir()
            for name, entry in [
                ("missing_files", {"cap": "x", "reason": "no files"}),
                ("empty_files", {"cap": "x", "reason": "empty files", "files": []}),
                ("star_glob", {"cap": "x", "reason": "global", "files": ["*"]}),
                ("globstar", {"cap": "x", "reason": "global", "files": ["**/*"]}),
                ("star_dot_star", {"cap": "x", "reason": "near-global", "files": ["*.*"]}),
                ("ext_glob", {"cap": "x", "reason": "near-global", "files": ["*.rs"]}),
                ("globstar_ext", {"cap": "x", "reason": "near-global", "files": ["**/*.rs"]}),
                ("root_star", {"cap": "x", "reason": "near-global", "files": ["id/*"]}),
                ("root_globstar", {"cap": "x", "reason": "near-global", "files": ["id/**"]}),
                ("root_ext", {"cap": "x", "reason": "near-global", "files": ["id/*.rs"]}),
                ("explorer_globstar", {"cap": "x", "reason": "near-global", "files": ["id-explorer/**"]}),
                ("double_star_filename", {"cap": "x", "reason": "embedded-globstar", "files": ["crates/**.rs"]}),
                ("double_star_mid_segment", {"cap": "x", "reason": "embedded-globstar", "files": ["crates/a**b.rs"]}),
            ]:
                with self.subTest(case=name):
                    al = Path(tmp) / f"{name}.json"
                    al.write_text(json.dumps({"version": 2, "entries": [entry]}), encoding="utf-8")
                    res = run_checker(
                        "--root",
                        str(root),
                        "--catalog-root",
                        str(PKGS_ID),
                        "--allowlist",
                        str(al),
                    )
                    self.assertEqual(res.returncode, 2, f"expected exit 2 for {name}")
                    self.assertIn("ERROR:", res.stderr)

    def test_rust_as_str_eq_and_raw_string_match_patterns_extracted(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "fake_root"
            src_dir = root / "src"
            src_dir.mkdir(parents=True)
            (src_dir / "dispatch.rs").write_text(
                '''
fn check(request: &Req) -> bool {
    if request.cap.as_str() == "evil.eq_as_str" {
        return true;
    }
    match request.cap.as_str() {
        r"evil.raw_pat" => true,
        r#"evil.raw_hash_pat"# if request.mode == r"guard.ignored" => {
            let _ = r#"body.ignored"#;
            true
        }
        "time.now" => false,
        _ => false,
    }
}
''',
                encoding="utf-8",
            )
            res = run_checker("--root", str(root), "--catalog-root", str(PKGS_ID), "--json")
            self.assertEqual(res.returncode, 1)
            payload = json.loads(res.stdout)
            caps = {entry["cap"] for entry in payload["unregistered"]}
            self.assertEqual(caps, {"evil.eq_as_str", "evil.raw_pat", "evil.raw_hash_pat"})

    def test_root_level_files_scanned_alongside_known_subdirs(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "fake_root"
            (root / "src").mkdir(parents=True)
            (root / "src" / "clean.rs").write_text("fn ok() {}\n", encoding="utf-8")
            (root / "app.toml").write_text(
                '[app]\nid = "root-level"\n\n[platforms]\npermissions = ["evil.root_toml"]\n',
                encoding="utf-8",
            )
            res = run_checker("--root", str(root), "--catalog-root", str(PKGS_ID), "--json")
            self.assertEqual(res.returncode, 1)
            payload = json.loads(res.stdout)
            caps = {entry["cap"] for entry in payload["unregistered"]}
            self.assertEqual(caps, {"evil.root_toml"})
            self.assertEqual(payload["unregistered"][0]["locations"][0]["file"], "app.toml")

    def test_repo_default_and_single_root_scan_clean(self) -> None:
        res_default = run_checker("--catalog-root", str(PKGS_ID), "--json")
        self.assertEqual(res_default.returncode, 0, res_default.stdout + res_default.stderr)
        payload = json.loads(res_default.stdout)
        self.assertEqual(payload["unregistered_count"], 0)
        self.assertGreaterEqual(payload["registered_count"], 105)

        res_single = run_checker("--root", str(PKGS_ID), "--catalog-root", str(PKGS_ID), "--json")
        self.assertEqual(res_single.returncode, 0, res_single.stdout + res_single.stderr)
        payload_single = json.loads(res_single.stdout)
        self.assertEqual(payload_single["unregistered_count"], 0)

    def test_roccap_comment_before_string_literal_is_detected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "fake_root"
            app_dir = root / "apps" / "demo"
            app_dir.mkdir(parents=True)
            (app_dir / "main.roc").write_text(
                '''
step = |req_id|
    RocCap.request(
        req_id,
        # comment before cap literal
        "evil.roc_cap",
        "{}"
    )

issue_it = |s|
    RocCap.issue(
        s,
        # another comment
        "evil.roc_issue" # trailing comment
    )
''',
                encoding="utf-8",
            )
            res = run_checker("--root", str(root), "--catalog-root", str(PKGS_ID), "--json")
            self.assertEqual(res.returncode, 1)
            payload = json.loads(res.stdout)
            caps = {entry["cap"] for entry in payload["unregistered"]}
            self.assertEqual(caps, {"evil.roc_cap", "evil.roc_issue"})

    def test_allowlist_single_star_glob_does_not_cross_directory_slashes(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            custom_allowlist = Path(tmp) / "allowlist.json"
            custom_allowlist.write_text(
                json.dumps(
                    {
                        "version": 2,
                        "entries": [
                            {
                                "cap": "evil.glob_bypass",
                                "reason": "Scoped to direct children of crates/ only.",
                                "files": ["crates/*.rs"],
                            }
                        ],
                    }
                ),
                encoding="utf-8",
            )
            root = Path(tmp) / "fake_root"
            (root / "crates").mkdir(parents=True)
            (root / "crates" / "direct.rs").write_text(
                'fn ok() { let _ = r#"{"cap":"evil.glob_bypass"}"#; }\n',
                encoding="utf-8",
            )
            ok_res = run_checker(
                "--root",
                str(root),
                "--catalog-root",
                str(PKGS_ID),
                "--allowlist",
                str(custom_allowlist),
            )
            self.assertEqual(ok_res.returncode, 0, ok_res.stdout + ok_res.stderr)

            deep_dir = root / "crates" / "sub" / "deep"
            deep_dir.mkdir(parents=True)
            (deep_dir / "evil.rs").write_text(
                'fn bad() { let _ = r#"{"cap":"evil.glob_bypass"}"#; }\n',
                encoding="utf-8",
            )
            fail_res = run_checker(
                "--root",
                str(root),
                "--catalog-root",
                str(PKGS_ID),
                "--allowlist",
                str(custom_allowlist),
                "--json",
            )
            self.assertEqual(fail_res.returncode, 1)
            payload = json.loads(fail_res.stdout)
            self.assertEqual(payload["unregistered_count"], 1)
            self.assertEqual(payload["unregistered"][0]["cap"], "evil.glob_bypass")
            self.assertTrue(payload["unregistered"][0]["allowlist_scope_violation"])
            self.assertEqual(
                payload["unregistered"][0]["locations"][0]["file"],
                "crates/sub/deep/evil.rs",
            )

    def test_rust_reversed_equality_and_as_ref_are_detected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "fake_root"
            src_dir = root / "src"
            src_dir.mkdir(parents=True)
            (src_dir / "rev.rs").write_text(
                '''
fn check(request: &Req) -> bool {
    if "evil.rev_eq" == request.cap {
        return true;
    }
    if "evil.rev_as_str" == request.cap.as_str() {
        return true;
    }
    if request.cap.as_ref() == "evil.fwd_as_ref" {
        return true;
    }
    if "evil.rev_as_ref" == request.cap.as_ref() {
        return true;
    }
    match request.cap.as_ref() {
        "evil.match_as_ref" => true,
        "time.now" => false,
        _ => false,
    }
}
''',
                encoding="utf-8",
            )
            res = run_checker("--root", str(root), "--catalog-root", str(PKGS_ID), "--json")
            self.assertEqual(res.returncode, 1)
            payload = json.loads(res.stdout)
            caps = {entry["cap"] for entry in payload["unregistered"]}
            self.assertEqual(
                caps,
                {
                    "evil.rev_eq",
                    "evil.rev_as_str",
                    "evil.fwd_as_ref",
                    "evil.rev_as_ref",
                    "evil.match_as_ref",
                },
            )

    def test_glob_matches_path_embedded_double_star_does_not_cross_slashes(self) -> None:
        import importlib.util

        spec = importlib.util.spec_from_file_location("check_static_caps_mod", SCRIPT)
        assert spec is not None and spec.loader is not None
        mod = importlib.util.module_from_spec(spec)
        sys.modules[spec.name] = mod
        try:
            spec.loader.exec_module(mod)
        finally:
            sys.modules.pop(spec.name, None)

        # Embedded `**` inside a filename segment must behave as single-segment `[^/]*`.
        self.assertTrue(mod._glob_matches_path("crates/foo.rs", "crates/**.rs"))
        self.assertFalse(mod._glob_matches_path("crates/sub/deep/evil.rs", "crates/**.rs"))
        self.assertTrue(mod._glob_matches_path("crates/axb.rs", "crates/a**b.rs"))
        self.assertFalse(mod._glob_matches_path("crates/a/sub/deep/b.rs", "crates/a**b.rs"))
        self.assertFalse(mod._glob_matches_path("crates/sub/evil.rs", "crates/***.rs"))
        # Standalone `**` segment still crosses directories as expected.
        self.assertTrue(mod._glob_matches_path("crates/sub/deep/ok.rs", "crates/**/*.rs"))
        self.assertTrue(mod._glob_matches_path("crates/ok.rs", "crates/**/*.rs"))

    def test_roccap_wants_json_ignores_commented_out_caps(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "fake_root"
            app_dir = root / "apps" / "demo"
            app_dir.mkdir(parents=True)
            (app_dir / "main.roc").write_text(
                '''
wants = |m|
    RocCap.wants_json(
        [
            # "commented.out.cap"
            "time.now",
        ],
        m.cap,
    )
''',
                encoding="utf-8",
            )
            res = run_checker("--root", str(root), "--catalog-root", str(PKGS_ID), "--json")
            self.assertEqual(res.returncode, 0, res.stdout + res.stderr)
            payload = json.loads(res.stdout)
            self.assertEqual(payload["unregistered_count"], 0)

    def test_glob_matches_path_bracket_classes_never_cross_slash_or_crash(self) -> None:
        import importlib.util

        spec = importlib.util.spec_from_file_location("check_static_caps_mod_brackets", SCRIPT)
        assert spec is not None and spec.loader is not None
        mod = importlib.util.module_from_spec(spec)
        sys.modules[spec.name] = mod
        try:
            spec.loader.exec_module(mod)
        finally:
            sys.modules.pop(spec.name, None)

        # Positive bracket classes containing or spanning `/` must never match `/`.
        self.assertFalse(mod._glob_matches_path("crates/a/b.rs", "crates/a[a/b]b.rs"))
        self.assertTrue(mod._glob_matches_path("crates/aab.rs", "crates/a[a/b]b.rs"))
        self.assertFalse(mod._glob_matches_path("crates/a/b.rs", "crates/a[.-0]b.rs"))
        self.assertTrue(mod._glob_matches_path("crates/a0b.rs", "crates/a[.-0]b.rs"))
        self.assertFalse(mod._glob_matches_path("crates//", "crates/[a/b]"))

        # Negated bracket classes with trailing `-` must not crash or corrupt the class.
        self.assertTrue(mod._glob_matches_path("crates/b.rs", "crates/[!a-].rs"))
        self.assertFalse(mod._glob_matches_path("crates/a.rs", "crates/[!a-].rs"))
        self.assertFalse(mod._glob_matches_path("crates/-.rs", "crates/[!a-].rs"))
        self.assertFalse(mod._glob_matches_path("crates//.rs", "crates/[!a-].rs"))
        self.assertTrue(mod._glob_matches_path("crates/+.rs", "crates/[!(-].rs"))
        self.assertFalse(mod._glob_matches_path("crates/(.rs", "crates/[!(-].rs"))
        self.assertFalse(mod._glob_matches_path("crates/-.rs", "crates/[!(-].rs"))
        self.assertTrue(mod._glob_matches_path("crates/x.rs", "crates/[!0-].rs"))

        # Malformed ranges like `[z-a]` must return False cleanly instead of raising re.error.
        self.assertFalse(mod._glob_matches_path("crates/b.rs", "crates/[z-a].rs"))

    def test_roccap_commented_out_calls_produce_zero_unregistered_findings(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "fake_root"
            app_dir = root / "apps" / "demo"
            app_dir.mkdir(parents=True)
            (app_dir / "main.roc").write_text(
                '''
# RocCap.wants_json(["commented.wants.cap"], m.cap)
# RocCap.wants_document(["commented.doc.cap"], m.cap)
# RocCap.request("r1", "commented.req.cap", "{}")
# RocCap.issue(s, "commented.issue.cap")
wants = |m| RocCap.wants_json(["time.now"], m.cap)
''',
                encoding="utf-8",
            )
            res = run_checker("--root", str(root), "--catalog-root", str(PKGS_ID), "--json")
            self.assertEqual(res.returncode, 0, res.stdout + res.stderr)
            payload = json.loads(res.stdout)
            self.assertEqual(payload["unregistered_count"], 0)


if __name__ == "__main__":
    unittest.main()
