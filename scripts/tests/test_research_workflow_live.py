# Copyright developing.today LLC & contributors to the project.
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Behavioral checks for live coordination (research_workflow_live).

Each test drives the public CLI in a disposable git repository. Git runs with
the caller's GIT_* variables removed and no global or system config, so the
repository under test is the temporary one and nothing else.
"""

from __future__ import annotations

import hashlib
import json
import os
from pathlib import Path
import re
import socket
import subprocess
import sys
import tempfile
import time
import unittest


SCRIPT = Path(__file__).resolve().parents[1] / "research_workflow.py"
CREATED = "2026-10-19T01:02:03Z"
STATE = re.compile(
    r"(<!-- workflow:state -->\n)(.*?)(\n<!-- /workflow:state -->)", re.S
)
ALL = ["C001", "C002", "C003", "C004"]


def clean_env(**extra):
    env = {
        key: value
        for key, value in os.environ.items()
        if not key.startswith(("GIT_", "RESEARCH_WORKFLOW_"))
    }
    env.update(GIT_CONFIG_GLOBAL=os.devnull, GIT_CONFIG_NOSYSTEM="1", **extra)
    return env


def edge(source, kind, target):
    return {"from": source, "to": target, "kind": kind, "reason": f"{kind} fixture."}


class Fixture(unittest.TestCase):
    """A four-concept package in a fresh git repository."""

    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(prefix="research-live-test-")
        self.addCleanup(self.temp.cleanup)
        self.scratch = Path(self.temp.name)
        self.root = self.scratch / "repo"
        self.make_repo(self.root)
        self.package = self.init()

    def make_repo(self, root):
        (root / ".agents").mkdir(parents=True)
        (root / "docs/requests").mkdir(parents=True)
        (root / "docs/plans").mkdir(parents=True)
        (root / "docs/workflow.md").write_text("# Workflow\n", encoding="utf-8")
        for catalog in ("requests", "plans"):
            (root / "docs" / catalog / "README.md").write_text(
                f"# {catalog.title()}\n", encoding="utf-8"
            )
        self.profile = {
            "version": 1,
            "workflow_docs": "docs/workflow.md",
            "requests_root": "docs/requests",
            "plans_root": "docs/plans",
            "reference_roots": ["docs"],
            "request_catalog": "docs/requests/README.md",
            "plan_catalog": "docs/plans/README.md",
            "issue_repository": "developing-today/code",
            "trunk": "main",
            "validation_commands": [],
        }
        self.write_profile(root)
        self.git("init", "-q", cwd=root)

    def write_profile(self, root=None):
        (root or self.root).joinpath(".agents/research-workflow.json").write_text(
            json.dumps(self.profile, indent=2) + "\n", encoding="utf-8"
        )

    def git(self, *args, cwd=None):
        return subprocess.run(
            ["git", "-c", "user.name=Test", "-c", "user.email=test@example.com"]
            + ["-c", "commit.gpgsign=false", *args],
            cwd=cwd or self.root,
            env=clean_env(),
            text=True,
            capture_output=True,
            check=True,
        ).stdout.strip()

    def run_cli(self, *args, now=None, cwd=None):
        env = clean_env(**({"RESEARCH_WORKFLOW_NOW": now} if now else {}))
        cwd = cwd or self.root
        return subprocess.run(
            [sys.executable, "-I", str(SCRIPT), *map(str, args), "--repo-root", cwd],
            cwd=cwd,
            env=env,
            text=True,
            capture_output=True,
            check=False,
        )

    def cli(self, *args, ok=True, now=None, cwd=None):
        result = self.run_cli(*args, now=now, cwd=cwd)
        if ok:
            self.assertEqual(
                result.returncode, 0, f"{args!r}\n{result.stdout}\n{result.stderr}"
            )
            return json.loads(result.stdout)
        self.assertNotEqual(result.returncode, 0, f"accepted {args!r}\n{result.stdout}")
        self.assertRegex(result.stderr, r"^error: [^\n]+\n$")
        return result.stderr

    def init(self):
        source = self.scratch / "input.txt"
        source.write_text("One.\n\nTwo.\n\nThree.\n\nFour.\n", encoding="utf-8")
        outline = {
            "title": "Live fixture",
            "concepts": [
                {
                    "title": f"Concept {n}",
                    "slug": f"concept-{n}",
                    "summary": f"Summary {n}.",
                    "source_lines": [[2 * n - 1, 2 * n - 1]],
                    "thoughts": [f"Thought {n}."],
                }
                for n in range(1, 5)
            ],
            "dependencies": [],
        }
        path = self.scratch / "outline.json"
        path.write_text(json.dumps(outline), encoding="utf-8")
        args = ["init", "--input", source, "--slug", "live", "--timestamp", CREATED]
        return Path(self.cli(*args, "--outline", path)["package"])

    def state(self):
        text = (self.package / "main.md").read_text(encoding="utf-8")
        return json.loads(STATE.search(text)[2])

    def update(self, change):
        """Apply change(state) to the package state block."""
        main = self.package / "main.md"
        state = self.state()
        change(state)
        payload = json.dumps(state, ensure_ascii=False, indent=2)
        text = STATE.sub(
            lambda m: m[1] + payload + m[3], main.read_text(encoding="utf-8")
        )
        main.write_text(text, encoding="utf-8")

    def concept(self, state, identifier):
        return next(c for c in state["concepts"] if c["id"] == identifier)

    def set_concept(self, identifier, **fields):
        self.update(lambda state: self.concept(state, identifier).update(fields))

    def complete(self, identifier):
        """Mark a concept done; check requires its stage placeholder to be gone."""
        path = self.package / self.concept(self.state(), identifier)["path"]
        text = path.read_bytes().decode("utf-8")
        text = text.replace("Pending: research", "Finished: research")
        path.write_bytes(text.encode("utf-8"))
        self.set_concept(identifier, status="done")

    def depend(self, *edges):
        self.update(lambda state: state.update(dependencies=list(edges)))

    def ready(self, **kwargs):
        return self.cli("ready", "--package", self.package, **kwargs)

    def locks(self, root=None):
        common = self.git(
            "rev-parse", "--path-format=absolute", "--git-common-dir", cwd=root
        )
        return Path(common) / "agent-work" / "locks"

    def lock(self, name, owner=None):
        """Write a lock the way `lease acquire` does: a directory with an owner file."""
        path = self.locks() / f"{name}.lock"
        path.mkdir(parents=True)
        if owner is not None:
            (path / "owner").write_text(owner + "\n", encoding="utf-8")
        return path

    def lock_scoped(self, scope, name, owner=None):
        """Write a lock under agent-work/<scope>/locks/, the documented layout."""
        path = self.locks().parent / scope / "locks" / f"{name}.lock"
        path.mkdir(parents=True)
        if owner is not None:
            (path / "owner").write_text(owner + "\n", encoding="utf-8")
        return path

    def snapshot(self):
        """Every file under the scratch directory, by path, with its bytes."""
        return {
            path: path.read_bytes()
            for path in self.scratch.rglob("*")
            if path.is_file() and ".git" not in path.relative_to(self.scratch).parts
        }


class ReadyTests(Fixture):
    """`ready` keeps taken and hint concepts out and orders the rest into waves."""

    def test_requires_edges_order_the_waves(self):
        self.depend(edge("C002", "requires", "C001"), edge("C003", "requires", "C002"))
        output = self.ready()
        self.assertEqual(output["waves"], [["C001", "C004"], ["C002"], ["C003"]])
        self.assertEqual(output["ready"], ["C001", "C004"])
        self.assertEqual(output["excluded"], {})

    def test_concepts_that_share_files_never_share_a_wave(self):
        pairs = [("C001", "C002"), ("C004", "C003"), ("C001", "C004")]
        self.depend(*(edge(a, "shares-files-with", b) for a, b in pairs))
        output = self.ready()
        self.assertEqual(output["waves"], [["C001", "C003"], ["C002", "C004"]])
        for wave in output["waves"]:
            for pair in pairs:
                self.assertFalse(set(pair) <= set(wave), f"{pair} share {wave}")

    def test_running_and_claimed_concepts_are_excluded(self):
        self.set_concept("C001", status="running")
        self.set_concept("C002", status="claimed")
        self.depend(
            edge("C003", "requires", "C001"),
            edge("C004", "shares-files-with", "C002"),
        )
        output = self.ready()
        self.assertEqual(
            output["excluded"], {"C001": ["status running"], "C002": ["status claimed"]}
        )
        self.assertEqual(output["running"], ["C001", "C002"])
        # C003 waits for running C001; C004 may not run beside C002, which shares its files.
        self.assertEqual(output["ready"], [])
        self.assertEqual(output["waves"], [[], ["C003", "C004"]])

    def test_claimed_and_running_tasks_exclude_their_concept(self):
        state = self.state()
        owned = (self.package / self.concept(state, "C002")["path"]).relative_to(
            self.root
        )
        tasks = [
            {"id": "T1", "concept": "C001", "stage": "S2", "status": "claimed"},
            # A facet's task takes its whole concept.
            {
                "id": "T2",
                "concept": "C002.1",
                "stage": "S2",
                "status": "running",
                "owner": "worker-b",
                "paths": [owned.as_posix()],
            },
            {"id": "T3", "concept": "C003", "stage": "S1", "status": "validated"},
        ]
        self.update(lambda state: state.update(tasks=tasks))
        output = self.ready()
        self.assertEqual(
            output["excluded"],
            {"C001": ["task T1 claimed at S2"], "C002": ["task T2 running at S2"]},
        )
        self.assertEqual(output["ready"], ["C003", "C004"])

    def test_hints_are_excluded_and_hold_what_requires_them(self):
        self.set_concept("C002", type="hint")
        self.depend(edge("C003", "requires", "C002"))
        output = self.ready()
        self.assertEqual(list(output["excluded"]), ["C002"])
        self.assertIn("hint", output["excluded"]["C002"][0])
        self.assertEqual(output["held"], ["C002", "C003"])
        self.assertEqual(output["waves"], [["C001", "C004"]])
        # Once the hint is answered it is done like any concept, and frees C003.
        self.complete("C002")
        output = self.ready()
        self.assertEqual(output["excluded"], {})
        self.assertEqual(output["held"], [])
        self.assertEqual(output["ready"], ["C001", "C003", "C004"])

    def test_running_hint_keeps_its_file_sharing_peer_out_of_wave_1(self):
        self.set_concept("C002", type="hint", status="running")
        self.depend(edge("C004", "shares-files-with", "C002"))
        output = self.ready()
        self.assertEqual(
            output["excluded"],
            {
                "C002": [
                    "status running",
                    "type hint: waits for a note or a human answer",
                ]
            },
        )
        self.assertEqual(output["running"], ["C002"])
        # C004 shares files with the running hint: never wave-1 ready.
        self.assertEqual(output["ready"], ["C001", "C003"])
        self.assertEqual(output["waves"], [["C001", "C003"], ["C004"]])

    def test_open_leases_exclude_their_concept_until_they_expire(self):
        owner = "worker-{} 2026-10-22T10:00:00Z 2026-10-22T10:20:00Z S2 research"
        self.lock(f"C001@{self.package.name}", owner.format("a"))
        self.lock("concept-C002", owner.format("b"))  # unscoped: every package
        self.lock(f"C003.2@{self.package.name}", owner.format("c"))  # a facet
        self.lock("C004@2026-10-19T00-00-00Z_research_other", owner.format("d"))
        self.lock("main.md", owner.format("e"))  # not a concept
        output = self.ready(now="2026-10-22T10:19:59Z")
        self.assertEqual(Path(output["leases"]), self.locks().parent)
        self.assertEqual(
            output["excluded"],
            {
                "C001": [
                    f"lease C001@{self.package.name}.lock held by worker-a until 2026-10-22T10:20:00Z"
                ],
                "C002": [
                    "lease concept-C002.lock held by worker-b until 2026-10-22T10:20:00Z"
                ],
                "C003": [
                    f"lease C003.2@{self.package.name}.lock held by worker-c until 2026-10-22T10:20:00Z"
                ],
            },
        )
        self.assertEqual(output["ready"], ["C004"])
        # A lease is open until its expiry time, then no longer counts.
        output = self.ready(now="2026-10-22T10:20:00Z")
        self.assertEqual(output["excluded"], {})
        self.assertEqual(output["ready"], ALL)

    def test_scoped_stage_and_package_leases_exclude_their_concept(self):
        owner = "worker-{} 2026-10-22T10:00:00Z 2026-10-22T10:20:00Z S2 research"
        self.lock_scoped(f"{self.package.name}-S2", "C001", owner.format("a"))
        self.lock_scoped(self.package.name, "C002", owner.format("b"))
        # Another package's own directory never excludes this package's concept.
        self.lock_scoped(
            "2026-10-19T00-00-00Z_research_other", "C003", owner.format("c")
        )
        # An @package suffix still wins over the directory it was filed under.
        self.lock_scoped(
            f"{self.package.name}-S2",
            "C004@2026-10-19T00-00-00Z_research_other",
            owner.format("d"),
        )
        output = self.ready(now="2026-10-22T10:19:59Z")
        self.assertEqual(
            output["excluded"],
            {
                "C001": [
                    "lease C001.lock held by worker-a until 2026-10-22T10:20:00Z"
                ],
                "C002": [
                    "lease C002.lock held by worker-b until 2026-10-22T10:20:00Z"
                ],
            },
        )
        self.assertEqual(output["ready"], ["C003", "C004"])

    def test_a_lock_still_being_written_counts_as_open(self):
        self.lock(f"C004@{self.package.name}")
        output = self.ready()
        self.assertEqual(list(output["excluded"]), ["C004"])
        self.assertIn("held by a new holder", output["excluded"]["C004"][0])

    def test_torn_owner_with_a_fresh_write_counts_as_open(self):
        path = self.lock(f"C001@{self.package.name}")
        # A renewal caught mid-rewrite: the owner file is torn, but freshly written.
        (path / "owner").write_text(
            "worker-a 2026-10-22T10:00:00Z", encoding="utf-8"
        )
        # Renewal rewrites the owner in place, so the lock directory stays old.
        old = time.time() - 3600
        os.utime(path, (old, old))
        output = self.ready(now="2026-10-22T10:19:59Z")
        self.assertEqual(list(output["excluded"]), ["C001"])
        self.assertIn("held by a new holder", output["excluded"]["C001"][0])


class ReceiptTests(Fixture):
    """`resolve-note` writes one receipt per note, exclusively, after validating it."""

    NOW = "2026-10-22T11:00:00Z"
    TARGET = "concepts/C002-concept-2.md#normalized-purpose"

    def setUp(self):
        super().setUp()
        body = self.scratch / "note.txt"
        body.write_text("Please weigh the shared lock directory.\n", encoding="utf-8")
        self.note = self.cli(
            "note",
            "--package",
            self.package,
            "--from",
            "C001",
            "--to",
            "C002",
            "--input",
            body,
        )["note"]
        self.receipt = self.package / "receipts" / Path(self.note).name

    def resolve_args(self, note=None, package=None, **fields):
        package = Path(package or self.package)
        values = {
            "by": "notes-reconcile for C002",
            "disposition": "acknowledged",
            "scanned": ["origin/main=0123456789abcdef0123456789abcdef01234567"],
            "target": self.TARGET,
            "reason": "Kept as a *constraint* for C002_research.",
        } | fields
        args = ["resolve-note", "--package", str(package), "--note", note or self.note]
        for key, value in values.items():
            entries = value if isinstance(value, (list, tuple)) else [value]
            for entry in entries:
                args += [f"--{key}", str(entry)]
        return args

    def resolve(self, note=None, ok=True, **fields):
        return self.cli(*self.resolve_args(note, **fields), ok=ok, now=self.NOW)

    def check(self, ok=True):
        return self.cli("check", "--package", self.package, "--require-resolved", ok=ok)

    def rewrite_note_body(self, body):
        path = self.package / self.note
        content = path.read_text(encoding="utf-8")
        end = content.index("<!-- /workflow:note -->") + len("<!-- /workflow:note -->")
        body_start = content.index("\n\n", end) + 2
        note_block = re.search(
            r"<!-- workflow:note -->\n(.*?)\n<!-- /workflow:note -->", content, re.S
        )
        metadata = json.loads(note_block[1])
        metadata["body_sha256"] = hashlib.sha256(body.encode("utf-8")).hexdigest()
        content = (
            content[: note_block.start(1)]
            + json.dumps(metadata, ensure_ascii=False, indent=2, sort_keys=True)
            + content[note_block.end(1) : body_start]
            + body
        )
        path.write_text(content, encoding="utf-8")

    def test_resolve_note_rejects_non_object_note_markers_with_named_errors(self):
        note_path = self.package / self.note
        original = note_path.read_bytes().decode("utf-8")
        marker = re.compile(
            r"(<!-- workflow:note -->\s*)(.*?)(\s*<!-- /workflow:note -->)", re.S
        )
        for malformed in ("[]", '"x"', "42", "null", "[1, 2]"):
            with self.subTest(marker=malformed):
                content, count = marker.subn(
                    lambda match: match.group(1) + malformed + match.group(3),
                    original,
                    count=1,
                )
                self.assertEqual(count, 1)
                note_path.write_bytes(content.encode("utf-8"))
                error = self.resolve(ok=False)
                self.assertIn(f"{note_path}: note marker must be a JSON object", error)
                self.assertNotIn("AttributeError", error)

    def test_resolve_note_rejects_non_object_resolution_blocks_with_named_errors(self):
        concept = self.package / "concepts/C002-concept-2.md"
        original = concept.read_bytes().decode("utf-8")
        for malformed in ("[]", '"x"', "42"):
            with self.subTest(resolution=malformed):
                concept.write_bytes(
                    (
                        original
                        + "\n<!-- workflow:resolution -->\n"
                        + malformed
                        + "\n<!-- /workflow:resolution -->\n"
                    ).encode("utf-8")
                )
                error = self.resolve(ok=False)
                self.assertIn(
                    f"{concept}: resolution block must be a JSON object", error
                )
                self.assertNotIn("AttributeError", error)
                self.assertFalse(self.receipt.exists())

    def test_resolve_note_ignores_resolution_blocks_for_other_notes(self):
        # Regression (Codex P2 on PR #7056): scanning a concept holding a
        # resolution for a DIFFERENT note must not overwrite the new
        # receipt payload.
        concept = self.package / "concepts/C002-concept-2.md"
        other = json.dumps(
            {"note": "notes/other-note.md", "disposition": "declined"},
            sort_keys=True,
        )
        concept.write_bytes(
            (
                concept.read_bytes().decode("utf-8")
                + "\n<!-- workflow:resolution -->\n"
                + other
                + "\n<!-- /workflow:resolution -->\n"
            ).encode("utf-8")
        )
        output = self.resolve()
        self.assertEqual(output["note"], self.note)
        self.assertEqual(output["disposition"], "acknowledged")
        self.assertEqual(output["target"], self.TARGET)
        payload = self.receipt.read_text(encoding="utf-8")
        self.assertIn(self.note, payload)
        self.assertNotIn("other-note", payload)

    def test_the_receipt_is_its_own_file_and_resolves_the_note(self):
        self.check(ok=False)
        before = self.snapshot()
        output = self.resolve()
        entry = {
            "at": self.NOW,
            "by": "notes-reconcile for C002",
            "disposition": "acknowledged",
            "note": self.note,
            "reason": "Kept as a *constraint* for C002_research.",
            "scanned": [
                {
                    "ref": "origin/main",
                    "sha": "0123456789abcdef0123456789abcdef01234567",
                }
            ],
            "target": self.TARGET,
        }
        self.assertEqual(output, {"receipt": f"receipts/{self.receipt.name}", **entry})
        after = self.snapshot()
        self.assertEqual(set(after) - set(before), {self.receipt})
        self.assertEqual({k: after[k] for k in before}, before)
        payload = json.dumps(entry, indent=2, sort_keys=True)
        self.assertEqual(
            self.receipt.read_text(encoding="utf-8"),
            f"# Receipt for {Path(self.note).stem}\n\n"
            f"```workflow-receipt\n{payload}\n```\n\n"
            f"- Note: [C001 to C002](../{self.note})\n"
            "- Disposition: `acknowledged` — Kept as a \\*constraint\\* for C002\\_research.\n"
            f"- Landed in: [{self.TARGET}](../{self.TARGET})\n",
        )
        self.check()
        status = self.cli("status", "--package", self.package)
        self.assertEqual(status["unresolved_notes"], [])

    def test_a_note_is_resolved_once(self):
        self.resolve()
        receipt = self.receipt.read_bytes()
        error = self.resolve(ok=False, disposition="declined", reason="Second answer.")
        self.assertIn("already has a receipt", error)
        self.assertEqual(self.receipt.read_bytes(), receipt)

    def test_concurrent_resolvers_create_exactly_one_receipt(self):
        env = clean_env(RESEARCH_WORKFLOW_NOW=self.NOW)
        runs = [
            subprocess.Popen(
                [sys.executable, "-I", str(SCRIPT)]
                + [str(x) for x in self.resolve_args(reason=f"Resolver {n}.")]
                + ["--repo-root", str(self.root)],
                cwd=self.root,
                env=env,
                text=True,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
            )
            for n in range(8)
        ]
        results = [(run, *run.communicate(timeout=120)) for run in runs]
        winners = [out for run, out, _ in results if run.returncode == 0]
        self.assertEqual(len(winners), 1, [err for _, _, err in results])
        for run, _, err in results:
            if run.returncode:
                self.assertIn("already has a receipt", err)
        reason = json.loads(winners[0])["reason"]
        self.assertIn(f"— {reason}\n", self.receipt.read_text(encoding="utf-8"))
        self.check()

    def test_concurrent_resolvers_across_worktrees_have_one_winner(self):
        self.git("add", "-A")
        self.git("commit", "-qm", "receipt fixture")
        other_root = self.scratch / "other-worktree"
        self.git("worktree", "add", "-b", "receipt-other", other_root, "HEAD")
        other_package = other_root / self.package.relative_to(self.root)
        env = clean_env(RESEARCH_WORKFLOW_NOW=self.NOW)
        runs = []
        for n in range(8):
            worktree, package = (
                (self.root, self.package) if n % 2 == 0 else (other_root, other_package)
            )
            runs.append(
                subprocess.Popen(
                    [sys.executable, "-I", str(SCRIPT)]
                    + [
                        str(x)
                        for x in self.resolve_args(
                            package=package, reason=f"Resolver {n}."
                        )
                    ]
                    + ["--repo-root", str(worktree)],
                    cwd=worktree,
                    env=env,
                    text=True,
                    stdout=subprocess.PIPE,
                    stderr=subprocess.PIPE,
                )
            )
        results = [(run, *run.communicate(timeout=120)) for run in runs]
        winners = [out for run, out, _ in results if run.returncode == 0]
        self.assertEqual(len(winners), 1, [err for _, _, err in results])
        for run, _, err in results:
            if run.returncode:
                self.assertIn("already has a receipt", err)
        receipts = [
            root / (self.receipt.relative_to(self.root))
            for root in (self.root, other_root)
            if (root / self.receipt.relative_to(self.root)).exists()
        ]
        self.assertEqual(len(receipts), 1)

    def test_live_claim_is_not_stolen_after_its_recorded_time(self):
        common = Path(
            self.git(
                "rev-parse", "--path-format=absolute", "--git-common-dir", cwd=self.root
            )
        )
        relative = self.package.relative_to(self.root).as_posix()
        digest = hashlib.sha256(f"{relative}/{self.receipt.name}".encode()).hexdigest()
        claim = common / "agent-work" / "receipt-claims" / f"{digest}.claim"
        claim.mkdir(parents=True)
        (claim / "owner.json").write_text(
            json.dumps(
                {
                    "at": "2000-01-01T00:00:00Z",
                    "host": socket.gethostname(),
                    "pid": os.getpid(),
                    "receipt": str(self.receipt.resolve()),
                    "state": "writing",
                }
            ),
            encoding="utf-8",
        )
        error = self.resolve(ok=False)
        self.assertIn("receipt claim in progress", error)
        self.assertFalse(self.receipt.exists())

    def test_note_marker_examples_in_fenced_body_are_ignored(self):
        self.rewrite_note_body(
            "Example:\n\n```markdown\n"
            '<!-- workflow:note -->\n{\\"id\\":\\"example\\"}\n'
            "<!-- /workflow:note -->\n```\n"
        )
        output = self.resolve()
        self.assertEqual(output["note"], self.note)

    def test_duplicate_real_note_headers_are_still_rejected(self):
        self.rewrite_note_body(
            "A second real header:\n\n<!-- workflow:note -->\n{}\n"
            "<!-- /workflow:note -->\n"
        )
        error = self.resolve(ok=False)
        self.assertIn("expected exactly one note marker", error)
        self.assertFalse(self.receipt.exists())

    def test_paths_that_are_not_notes_are_refused(self):
        notes = self.package / "notes"
        name = Path(self.note).name
        (notes / "sub").mkdir()
        for copy in (f"sub/{name}", f".{name}", f"{Path(name).stem}.txt"):
            (notes / copy).write_bytes((notes / name).read_bytes())
        (notes / "C001__to__C002__forged.md").write_text(
            "# C001 to C002\n\nNo note block here.\n", encoding="utf-8"
        )
        (notes / "C001__to__C002__linked.md").symlink_to(notes / name)
        outside = self.scratch / name
        outside.write_bytes((notes / name).read_bytes())
        before = self.snapshot()
        for value in (
            "main.md",
            "notes/../main.md",
            "concepts/C002-concept-2.md",
            f"receipts/{name}",
            f"notes/sub/{name}",
            f"notes/.{name}",
            f"notes/{Path(name).stem}.txt",
            "notes/C001__to__C002__forged.md",
            "notes/C001__to__C002__linked.md",
            "notes/C001__to__C002__missing.md",
            outside,
        ):
            with self.subTest(note=value):
                self.resolve(note=value, ok=False)
                self.assertEqual(self.snapshot(), before)
        self.assertFalse(self.receipt.parent.exists())

    def test_everything_is_validated_before_the_receipt_is_written(self):
        note = self.package / self.note
        original = note.read_bytes()
        cases = {
            "target without its anchor": {"target": "concepts/C002-concept-2.md#gone"},
            "anchorless target": {"target": "concepts/C002-concept-2.md"},
            "empty anchor": {"target": "concepts/C002-concept-2.md#"},
            "target outside the package": {"target": "../../outside.md"},
            "absolute target": {"target": "/etc/hostname"},
            "remote target": {"target": "https://example.com/C002.md"},
            "anchor-only target": {"target": "#c002"},
            "directory target": {"target": "concepts"},
            "blank reason": {"reason": "  "},
            "two-line reason": {"reason": "One.\nTwo."},
            "blank by": {"by": " "},
            "concept id is not an agent identity": {"by": "C002"},
            "reconciler names the wrong receiver": {"by": "notes-reconcile for C001"},
            "malformed scan": {"scanned": ["origin/main=not-a-sha"]},
            "invalid git ref": {
                "scanned": ["origin/../main=0123456789abcdef0123456789abcdef01234567"]
            },
            "scan without ref": {
                "scanned": ["=0123456789abcdef0123456789abcdef01234567"]
            },
            "duplicate scan ref": {
                "scanned": [
                    "origin/main=0123456789abcdef0123456789abcdef01234567",
                    "origin/main=abcdef0123456789abcdef0123456789abcdef01",
                ]
            },
        }
        before = self.snapshot()
        for label, fields in cases.items():
            with self.subTest(label):
                self.resolve(ok=False, **fields)
                self.assertEqual(self.snapshot(), before)
        refused = self.run_cli(*self.resolve_args(disposition="maybe"))
        self.assertEqual(refused.returncode, 2, refused.stderr)
        note.write_bytes(original.replace(b"shared lock", b"private lock"))
        before = self.snapshot()
        self.assertIn("hash mismatch", self.resolve(ok=False))
        self.assertEqual(self.snapshot(), before)

    def test_the_package_path_form_deferred_and_a_reconciler(self):
        output = self.resolve(
            note=self.package / self.note,
            disposition="deferred",
            by="notes-reconcile for C002",
            reason="Needs the storage decision. Revisit when: D001 is confirmed.",
        )
        self.assertEqual(output["by"], "notes-reconcile for C002")
        self.assertEqual(output["disposition"], "deferred")
        self.check()

    def test_resolve_requires_resolver_identity_and_scan_manifest(self):
        for flag in ("--by", "--scanned"):
            with self.subTest(flag=flag):
                args = self.resolve_args()
                position = args.index(flag)
                del args[position : position + 2]
                result = self.run_cli(*args)
                self.assertEqual(result.returncode, 2, result.stderr)
                self.assertIn(flag, result.stderr)
                self.assertFalse(self.receipt.parent.exists())

    def test_check_rejects_a_broken_or_duplicate_receipt(self):
        self.resolve()
        good = self.receipt.read_bytes()
        broken = {
            "unknown disposition": good.replace(b'"acknowledged"', b'"maybe"'),
            "missing target": good.replace(b"#normalized-purpose", b"#gone"),
            "invalid scanned ref": good.replace(
                b'"ref": "origin/main"', b'"ref": "origin/../main"'
            ),
            "extra key": good.replace(b'"at"', b'"extra": 1,\n  "at"'),
            "no block": good.replace(b"workflow-receipt", b"json"),
        }
        for label, content in broken.items():
            with self.subTest(label):
                self.receipt.write_bytes(content)
                self.check(ok=False)
        self.receipt.write_bytes(good)
        other = self.receipt.with_name("C001__to__C002__other.md")
        self.receipt.rename(other)
        self.assertIn("names another note", self.check(ok=False))
        other.rename(self.receipt)
        note = self.package / self.note
        note.rename(self.scratch / note.name)
        self.assertIn("missing note", self.check(ok=False))
        (self.scratch / note.name).rename(note)
        self.check()
        concept = self.package / "concepts/C002-concept-2.md"
        legacy = {"note": self.note, "disposition": "acknowledged"}
        concept.write_bytes(
            concept.read_bytes()
            + b"\n<!-- workflow:resolution -->\n"
            + json.dumps(legacy).encode()
            + b"\n<!-- /workflow:resolution -->\n"
        )
        self.assertIn("Duplicate note disposition", self.check(ok=False))


if __name__ == "__main__":
    unittest.main()
