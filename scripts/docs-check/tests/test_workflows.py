"""Validate all 7 .github/workflows/*-docs.yml files via yq and CI policy checks."""

from __future__ import annotations

import json
from pathlib import Path
import shutil
import subprocess
import sys
import unittest
from unittest import mock

_REPO_ROOT = Path(__file__).resolve().parent.parent.parent.parent

_DOCS_CHECK_DIR = _REPO_ROOT / "scripts/docs-check"
if str(_DOCS_CHECK_DIR) not in sys.path:
    sys.path.insert(0, str(_DOCS_CHECK_DIR))

from docs_check.books import BOOKS  # noqa: E402


WORKFLOW_SPECS: dict[str, dict[str, object]] = {
    "atlas-docs.yml": {
        "check_cmd": "scripts/docs-check/check_books.py --book atlas",
    },
    "code-book-docs.yml": {
        "check_cmd": "scripts/docs-check/check_books.py",
    },
    "fleet-docs.yml": {
        "check_cmd": "scripts/docs-check/check_books.py --book fleet",
    },
    "id-docs.yml": {
        "check_cmd": "scripts/docs-check/check_books.py --book id",
    },
    "lab-docs.yml": {
        "check_cmd": "scripts/docs-check/check_books.py --book lab",
    },
    "mcpx-docs.yml": {
        "check_cmd": "scripts/docs-check/check_books.py",
    },
    "pm-docs.yml": {
        "check_cmd": "scripts/docs-check/check_books.py --book pm-stack",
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


# The fleet dispatch runner image has no yq binary (GitHub-hosted
# ubuntu-latest ships one), so tests that load real workflow files
# through yq skip there instead of erroring (#19083). The lookup
# mirrors _find_yq exactly.
_YQ_AVAILABLE = shutil.which("yq") is not None or Path("/usr/bin/yq").is_file()
requires_yq = unittest.skipUnless(
    _YQ_AVAILABLE, "yq binary not available in this environment"
)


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
    @requires_yq
    def test_all_seven_docs_workflows_valid_yaml_and_wired(self) -> None:
        wf_dir = _REPO_ROOT / ".github" / "workflows"
        for filename, spec in WORKFLOW_SPECS.items():
            wf_path = wf_dir / filename
            with self.subTest(workflow=filename):
                self.assertTrue(wf_path.is_file(), msg=f"Missing workflow: {wf_path}")
                raw_text = wf_path.read_text(encoding="utf-8")
                self.assertIn("    branches: [main]", raw_text)

                doc = _load_workflow_via_yq(wf_path)
                # Oracle: other books, PRs, manual checks and nightlies never
                # share a lane. A running publication is never interrupted.
                self.assertEqual(
                    doc.get("concurrency"),
                    {
                        "group": (
                            "docs-${{ github.workflow }}-"
                            "${{ github.event_name == 'push' && github.ref == 'refs/heads/main' "
                            "&& 'main' || github.run_id }}"
                        ),
                        "cancel-in-progress": False,
                    },
                )
                # YAML 1.1 parsers decode unquoted `on:` as `"true"`; YAML 1.2 keeps `"on"`.
                triggers = doc.get("on") if "on" in doc else doc.get("true")
                self.assertIsInstance(
                    triggers, dict, msg=f"Missing `on:` in {filename}"
                )
                assert isinstance(triggers, dict)

                # Docs workflows are main/manual only except id-docs' narrow,
                # path-filtered roster and browser catalog validation.
                self.assertIn("push", triggers)
                self.assertEqual(triggers["push"]["branches"], ["main"])

                if filename == "id-docs.yml":
                    self.assertIn(
                        "python3 -B pkgs/id-explorer/catalog.py --write",
                        raw_text,
                    )
                    self.assertEqual(
                        triggers.get("pull_request", {}).get("paths"),
                        [
                            ".github/workflows/id-docs.yml",
                            "pkgs/id/apps/**/app.toml",
                            "pkgs/id/apps/**/web/build.sh",
                            "pkgs/id/examples/tutorials/notes-wall/app.toml",
                            "pkgs/id/examples/tutorials/notes-wall/web/build.sh",
                            "pkgs/id-explorer/catalog.py",
                            "pkgs/id-explorer/services/**/index.html",
                            "pkgs/id/book/reference/app-roster.md",
                            "pkgs/id/scripts/app_roster.py",
                            "pkgs/id/scripts/test_app_roster.py",
                        ],
                    )
                    for forbidden in (
                        "pull_request_target",
                        "pull_request_review",
                        "pull_request_review_comment",
                        "merge_group",
                    ):
                        self.assertNotIn(forbidden, triggers)
                else:
                    for forbidden in (
                        "pull_request",
                        "pull_request_target",
                        "pull_request_review",
                        "pull_request_review_comment",
                        "merge_group",
                    ):
                        self.assertNotIn(
                            forbidden,
                            triggers,
                            msg=f"CI policy forbids '{forbidden}' trigger in {filename}",
                        )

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
                # #20540: actions are SHA-pinned repo-wide; the docs
                # workflows' first step is the pinned checkout.
                self.assertEqual(
                    build_steps[0].get("uses"),
                    "actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1",
                )

                step_1_run = str(build_steps[1].get("run", ""))
                step_2_run = str(build_steps[2].get("run", ""))
                self.assertIn(
                    'unittest discover -s scripts/docs-check -p "test_*.py"',
                    step_1_run,
                )
                self.assertIn(str(spec["check_cmd"]), step_2_run)
                if filename in ("code-book-docs.yml", "mcpx-docs.yml"):
                    self.assertNotIn("--book", step_2_run)

                if filename == "mcpx-docs.yml":
                    all_runs = "\n".join(str(s.get("run", "")) for s in build_steps)
                    self.assertIn(
                        "lychee",
                        all_runs,
                        msg="mcpx-docs.yml must preserve upstream offline lychee link check",
                    )

    @requires_yq
    def test_main_pushes_follow_book_inputs_and_pages_publishes_the_union(self) -> None:
        # Oracle: each mdBook's source, config and renderer must reach its own
        # build and the only publisher. Validation-only changes stay local.
        books = {}
        for book in BOOKS:
            name = "pm" if book.slug == "pm-stack" else book.slug
            books[name] = {
                f"{book.root_rel}/{book.default_src}/**",
                f"{book.root_rel}/book.toml",
                f"{book.root_rel}/docs.nix",
            }
        books["atlas"].update(
            {
                "pkgs/atlas-search/docs/check_book_coverage.py",
                "pkgs/atlas-search/crates/atlas-core/src/lib.rs",
                "pkgs/atlas-search/crates/atlas-proto/query-parameters-v1.json",
            }
        )
        books["mcpx"].update(
            {
                "pkgs/mcpx/agents-docs/**",
                "pkgs/mcpx/go.mod",
                "pkgs/mcpx/go.sum",
                "pkgs/mcpx/go-toolchain.nix",
                "pkgs/mcpx/tools/docs-history/**",
                "pkgs/mcpx/tools/docs-twins/**",
            }
        )
        shared = {"flake.nix", "flake.lock", "lib/default.nix", "scripts/docs-check/**"}
        self.assertEqual({f"{name}-docs.yml" for name in books}, set(WORKFLOW_SPECS))
        for name, inputs in books.items():
            filename = f".github/workflows/{name}-docs.yml"
            with self.subTest(workflow=filename):
                doc = _load_workflow_via_yq(_REPO_ROOT / filename)
                triggers = doc.get("on", doc.get("true"))
                push = triggers["push"]
                expected = shared | {filename} | inputs
                if name == "mcpx":
                    expected.update(*books.values())
                if name == "id":
                    # The generated roster itself is covered by book/**.
                    expected.update(
                        set(triggers["pull_request"]["paths"])
                        - {
                            "pkgs/id/book/reference/app-roster.md",
                        }
                    )
                    expected.update(
                        {
                            "pkgs/id-explorer/src/app-metadata.json",
                            "pkgs/id-explorer/store/cabinet-icons/**/*.svg",
                            "pkgs/id/contract/shell-contract.v1.json",
                            "pkgs/id/examples/roc-gemini/platform.roc",
                            "pkgs/id/examples/roc-gemini/demo.roc",
                            "pkgs/id/examples/roc-world/platform.roc",
                            "pkgs/id/crates/id-core/src/world_presentation.rs",
                            "pkgs/id/web/src/world.ts",
                        }
                    )
                if name == "code-book":
                    expected.update(
                        {
                            "pkgs/bedside-and-away/WORK-GRAPH.md",
                            "pkgs/mcpx/README.md",
                            "doc/agents/atlas-search.md",
                            "doc/agents/priority-playbook.md",
                            "doc/agents/p0-p3-priority-playbook.md",
                            ".agents/skills/fleet-operations/SKILL.md",
                        }
                    )
                self.assertEqual(set(push), {"branches", "paths"})
                self.assertCountEqual(push["paths"], expected)

    @requires_yq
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

    def test_ci_policy_agreement_script_passes(self) -> None:
        policy_script = (
            _REPO_ROOT / ".github" / "scripts" / "check-ci-policy-agreement.sh"
        )
        if not policy_script.is_file():
            return
        proc = subprocess.run(
            ["bash", str(policy_script)],
            cwd=str(_REPO_ROOT),
            capture_output=True,
            text=True,
            encoding="utf-8",
            check=False,
        )
        self.assertEqual(
            proc.returncode,
            0,
            msg=(
                f"check-ci-policy-agreement.sh failed (rc={proc.returncode}):\n"
                f"STDOUT:\n{proc.stdout}\nSTDERR:\n{proc.stderr}"
            ),
        )

    def test_load_workflow_via_yq_mikefarah_v4_fallback(self) -> None:
        fake_path = Path("/tmp/fake-docs.yml")
        yaml_stdout = "name: Docs\non:\n  push:\n    branches: [main]\n"
        json_stdout = json.dumps(
            {"name": "Docs", "on": {"push": {"branches": ["main"]}}}
        )

        calls: list[list[str]] = []

        def fake_run(
            cmd: list[str], **kwargs: object
        ) -> subprocess.CompletedProcess[str]:
            calls.append(list(cmd))
            if "-o=json" in cmd:
                return subprocess.CompletedProcess(
                    cmd, 0, stdout=json_stdout, stderr=""
                )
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
