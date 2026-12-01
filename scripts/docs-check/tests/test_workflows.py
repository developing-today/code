"""Validate all 7 .github/workflows/*-docs.yml files via yq and structural checks."""

from __future__ import annotations

import json
from pathlib import Path
import shutil
import subprocess
import sys
import unittest
from unittest import mock

_REPO_ROOT = Path(__file__).resolve().parent.parent.parent.parent

WORKFLOW_SPECS: dict[str, dict[str, object]] = {
    "atlas-docs.yml": {
        "check_cmd": "scripts/docs-check/check_books.py --book atlas",
        "required_paths": [
            "pkgs/atlas-search/book.toml",
            "pkgs/atlas-search/book/**",
            "scripts/docs-check/**",
            ".github/workflows/atlas-docs.yml",
        ],
    },
    "code-book-docs.yml": {
        "check_cmd": "scripts/docs-check/check_books.py",
        "required_paths": [
            "pkgs/code-book/book.toml",
            "pkgs/code-book/book/**",
            "pkgs/bedside-and-away/WORK-GRAPH.md",
            "doc/agents/priority-playbook.md",
            "scripts/docs-check/**",
            ".github/workflows/code-book-docs.yml",
        ],
    },
    "fleet-docs.yml": {
        "check_cmd": "scripts/docs-check/check_books.py --book fleet",
        "required_paths": [
            "pkgs/fleet/book.toml",
            "pkgs/fleet/book/**",
            "scripts/docs-check/**",
            ".github/workflows/fleet-docs.yml",
        ],
    },
    "id-docs.yml": {
        "check_cmd": "scripts/docs-check/check_books.py --book id",
        "required_paths": [
            "pkgs/id/book.toml",
            "pkgs/id/book/**",
            "scripts/docs-check/**",
            ".github/workflows/id-docs.yml",
        ],
    },
    "lab-docs.yml": {
        "check_cmd": "scripts/docs-check/check_books.py --book lab",
        "required_paths": [
            "pkgs/lab/book.toml",
            "pkgs/lab/book/**",
            "scripts/docs-check/**",
            ".github/workflows/lab-docs.yml",
        ],
    },
    "mcpx-docs.yml": {
        "check_cmd": "scripts/docs-check/check_books.py",
        "required_paths": [
            "pkgs/mcpx/book.toml",
            "pkgs/mcpx/docs/**",
            "pkgs/mcpx/README.md",
            "pkgs/mcpx/docs.nix",
            "scripts/docs-check/**",
            ".github/workflows/mcpx-docs.yml",
        ],
    },
    "pm-docs.yml": {
        "check_cmd": "scripts/docs-check/check_books.py --book pm-stack",
        "required_paths": [
            "pm-stack/book.toml",
            "pm-stack/book/**",
            "scripts/docs-check/**",
            ".github/workflows/pm-docs.yml",
        ],
    },
}

EXPECTED_MAIN_DEPLOY_GUARD = (
    "github.ref == 'refs/heads/main' && "
    "(github.event_name == 'push' || github.event_name == 'workflow_dispatch')"
)


def _find_yq() -> str:
    yq = shutil.which("yq") or "/usr/bin/yq"
    if not Path(yq).is_file():
        raise RuntimeError(f"yq binary not found at {yq}")
    return yq


def _load_workflow_via_yq(path: Path) -> dict[str, object]:
    yq = _find_yq()
    proc = subprocess.run(
        [yq, ".", str(path)],
        capture_output=True,
        text=True,
        encoding="utf-8",
        check=False,
    )
    if proc.returncode != 0:
        raise AssertionError(
            f"yq failed on {path} (rc={proc.returncode}): {proc.stderr}"
        )
    try:
        parsed = json.loads(proc.stdout)
    except json.JSONDecodeError:
        # GitHub Actions ubuntu-latest ships mikefarah/yq v4, where `yq .`
        # validates and outputs YAML, requiring `-o=json` for JSON output.
        proc_json = subprocess.run(
            [yq, "-o=json", ".", str(path)],
            capture_output=True,
            text=True,
            encoding="utf-8",
            check=False,
        )
        if proc_json.returncode != 0:
            raise AssertionError(
                f"yq -o=json failed on {path} (rc={proc_json.returncode}): {proc_json.stderr}"
            )
        parsed = json.loads(proc_json.stdout)
    if not isinstance(parsed, dict):
        raise AssertionError(f"Expected YAML mapping in {path}, got {type(parsed)}")
    return parsed


class DocsWorkflowTests(unittest.TestCase):
    def test_all_seven_docs_workflows_valid_yaml_and_wired(self) -> None:
        wf_dir = _REPO_ROOT / ".github" / "workflows"
        for filename, spec in WORKFLOW_SPECS.items():
            wf_path = wf_dir / filename
            with self.subTest(workflow=filename):
                self.assertTrue(wf_path.is_file(), msg=f"Missing workflow: {wf_path}")
                raw_text = wf_path.read_text(encoding="utf-8")
                self.assertIn("    branches: [main]", raw_text)

                doc = _load_workflow_via_yq(wf_path)
                # YAML 1.1 parsers decode unquoted `on:` as `"true"`; YAML 1.2 keeps `"on"`.
                triggers = doc.get("on") if "on" in doc else doc.get("true")
                self.assertIsInstance(triggers, dict, msg=f"Missing `on:` in {filename}")
                assert isinstance(triggers, dict)

                # Triggers: push, pull_request (with paths), schedule (cron), workflow_dispatch
                self.assertIn("push", triggers)
                self.assertEqual(triggers["push"]["branches"], ["main"])

                self.assertIn("pull_request", triggers)
                pr_cfg = triggers["pull_request"]
                self.assertEqual(pr_cfg["branches"], ["main"])
                pr_paths = pr_cfg["paths"]
                for req_path in spec["required_paths"]:  # type: ignore[attr-defined]
                    self.assertIn(req_path, pr_paths)

                self.assertIn("schedule", triggers)
                sched = triggers["schedule"]
                self.assertTrue(
                    any(item.get("cron") == "17 7 * * *" for item in sched),
                    msg=f"Expected nightly cron '17 7 * * *' in {filename}",
                )
                self.assertIn("workflow_dispatch", triggers)

                # Build job steps: checkout -> unittest -> check_books.py -> nix-installer
                jobs = doc["jobs"]
                assert isinstance(jobs, dict)
                build_steps = jobs["build"]["steps"]
                self.assertGreaterEqual(len(build_steps), 4)
                self.assertEqual(build_steps[0].get("uses"), "actions/checkout@v7")

                step_1_run = str(build_steps[1].get("run", ""))
                step_2_run = str(build_steps[2].get("run", ""))
                self.assertIn(
                    "unittest discover -s scripts/docs-check -p \"test_*.py\"",
                    step_1_run,
                )
                self.assertIn(str(spec["check_cmd"]), step_2_run)
                if filename in ("code-book-docs.yml", "mcpx-docs.yml"):
                    self.assertNotIn("--book", step_2_run)

    def test_mcpx_deploy_and_publish_remain_main_only(self) -> None:
        wf_path = _REPO_ROOT / ".github" / "workflows" / "mcpx-docs.yml"
        doc = _load_workflow_via_yq(wf_path)
        jobs = doc["jobs"]
        assert isinstance(jobs, dict)

        for job_name in ("deploy", "publish"):
            self.assertIn(job_name, jobs)
            guard = jobs[job_name].get("if")
            self.assertEqual(
                guard,
                EXPECTED_MAIN_DEPLOY_GUARD,
                msg=f"mcpx-docs.yml job '{job_name}' guard changed: {guard!r}",
            )

    def test_load_workflow_via_yq_mikefarah_v4_fallback(self) -> None:
        fake_path = Path("/tmp/fake-docs.yml")
        yaml_stdout = "name: Docs\non:\n  push:\n    branches: [main]\n"
        json_stdout = json.dumps({"name": "Docs", "on": {"push": {"branches": ["main"]}}})

        calls: list[list[str]] = []

        def fake_run(cmd: list[str], **kwargs: object) -> subprocess.CompletedProcess[str]:
            calls.append(list(cmd))
            if "-o=json" in cmd:
                return subprocess.CompletedProcess(cmd, 0, stdout=json_stdout, stderr="")
            return subprocess.CompletedProcess(cmd, 0, stdout=yaml_stdout, stderr="")

        with (
            mock.patch.object(
                sys.modules[__name__], "_find_yq", return_value="/usr/local/bin/yq"
            ),
            mock.patch.object(subprocess, "run", side_effect=fake_run),
        ):
            parsed = _load_workflow_via_yq(fake_path)

        self.assertEqual(
            parsed,
            {"name": "Docs", "on": {"push": {"branches": ["main"]}}},
        )
        self.assertEqual(
            calls,
            [
                ["/usr/local/bin/yq", ".", str(fake_path)],
                ["/usr/local/bin/yq", "-o=json", ".", str(fake_path)],
            ],
        )


if __name__ == "__main__":
    unittest.main()
