#!/usr/bin/env python3
"""Property, model-based, and mutation test suite for scripts/delivery_evidence.py.

Pure Python stdlib (no network, no cargo, no hypothesis). Runs under `python3 -I`.
Every test names its decidable oracle per doc/agents/testing-doctrine.md:
  - no-io-on-usage-error
  - get-only
  - interval-reference
  - predicate-definition
  - deploy.py-differential
  - peel-rule
  - settle-or-inconclusive
  - bounded-retry
  - canonical-form
  - injected-set-absent
  - protocol-model
  - mutant-killed
  - links-resolve
  - schema-v1

Usage:
  python3 -I scripts/test_delivery_evidence.py
  python3 -I scripts/test_delivery_evidence.py --seed 42 --cases 200
"""

from __future__ import annotations

import copy
import hashlib
import importlib.util
import json
import os
import random
import stat
import subprocess
import sys
import tempfile
import unittest
from datetime import datetime, timedelta, timezone
from pathlib import Path
from typing import Any

HERE = Path(__file__).resolve().parent
SCRIPT_PATH = HERE / "delivery_evidence.py"
SCHEMA_PATH = HERE / "delivery_evidence.schema.json"
DEPLOY_PY_PATH = HERE.parent / "pkgs" / "deploy" / "deploy.py"


def _load_module(name: str, path: Path) -> Any:
    spec = importlib.util.spec_from_file_location(name, str(path))
    assert spec is not None and spec.loader is not None
    mod = importlib.util.module_from_spec(spec)
    sys.modules[name] = mod
    spec.loader.exec_module(mod)
    return mod


DE = _load_module("delivery_evidence", SCRIPT_PATH)
SCHEMA = json.loads(SCHEMA_PATH.read_text(encoding="utf-8"))

DEFAULT_SEED = int(os.environ.get("DE_TEST_SEED", "20261219"))
DEFAULT_CASES = int(os.environ.get("DE_TEST_CASES", "80"))


def _sha(label: str) -> str:
    return hashlib.sha1(label.encode("utf-8")).hexdigest()


def _digest(label: str) -> str:
    return "sha256:" + hashlib.sha256(label.encode("utf-8")).hexdigest()


def _iso(base: datetime, offset_s: int) -> str:
    return (base + timedelta(seconds=offset_s)).strftime("%Y-%m-%dT%H:%M:%SZ")


def _attestation(
    app: str,
    version: str,
    commit: str,
    *,
    run_id: int = 1001,
    workflow: str = "delivery",
    conclusion: str = "success",
    unit_tags: list[str] | None = None,
    artifact: str | None = None,
    fleet: str | None = None,
) -> str:
    lines = [
        "release-attestation:v1",
        f"app: {app}",
        f"version: {version}",
        f"commit: {commit}",
        f"gate: main-gate + {workflow}",
        f"run: {workflow} {run_id} {conclusion} {commit}",
        "actor: developing-today-fleet[bot]",
        "tool: deploy.py 1.0",
        "at: 2026-12-19T12:00:00Z",
    ]
    if artifact:
        lines.append(f"artifact: {artifact}")
    if fleet:
        lines.append(f"fleet: {fleet}")
    if unit_tags is not None:
        lines.append(f"unit-tags: {','.join(unit_tags)}")
    return "\n".join(lines)


def _job(
    jid: int,
    name: str,
    base: datetime,
    c_off: int,
    s_off: int,
    e_off: int,
    *,
    conclusion: str = "success",
    runner_id: int | None = 500,
    labels: list[str] | None = None,
    steps: list[dict[str, Any]] | None = None,
    run_id: int = 100,
    attempt: int = 1,
) -> dict[str, Any]:
    if runner_id is None:
        ts = _iso(base, c_off)
        c_ts = s_ts = e_ts = ts
    else:
        c_ts, s_ts, e_ts = _iso(base, c_off), _iso(base, s_off), _iso(base, e_off)
    return {
        "id": jid,
        "run_id": run_id,
        "run_attempt": attempt,
        "name": name,
        "status": "completed",
        "conclusion": conclusion,
        "created_at": c_ts,
        "started_at": s_ts,
        "completed_at": e_ts,
        "runner_id": runner_id,
        "labels": ["ubuntu-latest"] if labels is None else list(labels),
        "check_run_id": jid,
        "html_url": f"https://github.com/developing-today/code/actions/runs/{run_id}/job/{jid}",
        "steps": steps or [],
    }


def _ls_remote_annotated(entries: list[tuple[str, str, str]]) -> str:
    """entries: [(tag_name, tag_obj_sha, commit_sha)]"""
    lines = []
    for name, tobj, csha in entries:
        lines.append(f"{tobj} refs/tags/{name}")
        lines.append(f"{csha} refs/tags/{name}^{{}}")
    return "\n".join(lines) + ("\n" if entries else "")


def build_positive_world() -> tuple[dict[str, Any], dict[str, Any]]:
    """Model-based positive world where ALL 22 proofs (P1-P8, X1-X14) pass."""
    t0 = datetime(2026, 12, 19, 12, 0, 0, tzinfo=timezone.utc)
    s0 = _sha("c0")
    s1 = _sha("c1")
    s2 = _sha("c2")
    s3 = _sha("c3")
    d_a = _digest("artifact-a")
    d_f0 = _digest("fleet-0.2.0")
    d_f1 = _digest("fleet-0.3.0")
    d_plan = _digest("iac-plan-1")

    dep_map = {
        "schema_version": 1,
        "ignore": ["docs/**", "**/*.md"],
        "units": {
            "lib": {
                "kind": "lib",
                "paths": ["sandbox/lib/**"],
                "shared_inputs": ["tooling/**"],
                "deps": [],
            },
            "app-a": {
                "kind": "binary",
                "paths": ["sandbox/app-a/**"],
                "shared_inputs": ["locks/bin.lock", "tooling/**"],
                "deps": ["lib"],
            },
            "app-b": {
                "kind": "binary",
                "paths": ["sandbox/app-b/**"],
                "shared_inputs": ["locks/bin.lock", "tooling/**"],
                "deps": ["lib"],
            },
            "app-c": {
                "kind": "binary",
                "paths": ["sandbox/app-c/**"],
                "shared_inputs": ["locks/bin.lock"],
                "deps": ["app-b"],
            },
            "solo": {
                "kind": "binary",
                "paths": ["sandbox/solo/**"],
                "shared_inputs": ["locks/bin.lock", "tooling/**"],
                "deps": [],
            },
        },
    }

    wf_good = (
        "name: Delivery\n"
        "on:\n"
        "  push:\n"
        "    branches: [main]\n"
        "permissions:\n"
        "  contents: read\n"
        "jobs:\n"
        "  gate:\n"
        "    runs-on: ubuntu-latest\n"
        "    env:\n"
        "      BWS: ${{ secrets.BWS_ACCESS_TOKEN }}\n"
        "      OP: ${{ secrets.OP_SERVICE_ACCOUNT_TOKEN }}\n"
        "      TOK: ${{ secrets.GITHUB_TOKEN }}\n"
    )

    proofs = [
        {"id": "P1", "scenario": "docs-only no-op", "base_sha": s0, "batch_sha": s1},
        {
            "id": "P2",
            "scenario": "changed unit deploys from main",
            "base_sha": s0,
            "batch_sha": s1,
            "units": ["app-a"],
            "t0_push_at": _iso(t0, 0),
            "t0_source": "gate-run",
        },
        {
            "id": "P3",
            "scenario": "shared lib selects dependents",
            "base_sha": s0,
            "batch_sha": s1,
        },
        {
            "id": "P4",
            "scenario": "app-a fails, app-c blocked, solo releases",
            "base_sha": s0,
            "batch_sha": s1,
            "failing_unit": "app-a",
            "dependent_unit": "app-c",
            "independent_unit": "solo",
        },
        {
            "id": "P5",
            "scenario": "app-a carries forward on B2",
            "base_sha": s0,
            "prev_batch_sha": s1,
            "last_released_sha": s0,
            "batch_sha": s2,
            "failing_unit": "app-a",
            "independent_unit": "solo",
        },
        {
            "id": "P6",
            "scenario": "overlapping A and B on wrk",
            "units": ["wrk"],
            "expected_b_version": s2,
        },
        {
            "id": "P7",
            "scenario": "rerun attempt 2 idempotent",
            "expected_tag": "app-a/v0.2.0",
            "batch_sha": s1,
            "fault_variant": True,
        },
        {"id": "P8", "scenario": "fleet self-release", "batch_sha": s1},
        {
            "id": "X1",
            "scenario": "binary-only release",
            "prerelease": True,
            "destination_type": "github-release",
        },
        {"id": "X2", "scenario": "tofu IaC deploy", "batch_sha": s1},
        {"id": "X3", "scenario": "non-main production guard"},
        {"id": "X4", "scenario": "plan-only"},
        {"id": "X5", "scenario": "unmapped path conservative"},
        {"id": "X6", "scenario": "stale evidence refused"},
        {"id": "X7", "scenario": "post-promote verify fail + fix-forward"},
        {
            "id": "X8",
            "scenario": "timing separation",
            "t0_push_at": _iso(t0, 0),
            "t0_source": "gate-run",
        },
        {"id": "X9", "scenario": "two-secret clean env"},
        {
            "id": "X10",
            "scenario": "15-min batching/coalescing",
            "coalesced_shas": [s1, s2],
            "t0_push_at": _iso(t0, 0),
        },
        {
            "id": "X11",
            "scenario": "fallback schedule light + recovery",
            "surrogate": True,
        },
        {"id": "X12", "scenario": "artifact reuse digest equality"},
        {
            "id": "X13",
            "scenario": "repo + unit tags same commit",
            "repo_tag": "repo/v0.2.0",
            "unit_tags": ["app-a/v0.2.0", "solo/v0.2.0"],
            "passing_units": ["app-a", "solo"],
            "batch_sha": s1,
        },
        {
            "id": "X14",
            "scenario": "permissions least privilege",
            "expected_app_author": "developing-today-fleet[bot]",
        },
    ]
    manifest = {
        "schema": "fleet.proof-manifest/v1",
        "repo": "developing-today/code",
        "proofs": proofs,
    }

    data: dict[str, Any] = {
        "repo/branch/main": {"name": "main", "protected": True, "commit_sha": s2},
        "repo/actions/permissions/workflow": {
            "default_workflow_permissions": "read",
            "can_approve_pull_request_reviews": False,
        },
        "repo/actions/secrets": {
            "names": ["BWS_ACCESS_TOKEN", "OP_SERVICE_ACCOUNT_TOKEN"]
        },
        "repo/org/secrets": {"names": []},
        "repo/environments": {"environments": []},
        # P1
        "proof/P1/runs": [
            {
                "id": 101,
                "event": "push",
                "head_branch": "main",
                "head_sha": s1,
                "conclusion": "success",
                "jobs": [
                    _job(1, "gate: classify", t0, 0, 2, 15, runner_id=10, run_id=101),
                    _job(
                        2,
                        "build: app-a",
                        t0,
                        0,
                        0,
                        0,
                        conclusion="skipped",
                        runner_id=None,
                        labels=["ubuntu-latest"],
                        run_id=101,
                    ),
                ],
            }
        ],
        "proof/P1/control_runs": [
            {
                "id": 102,
                "event": "push",
                "head_branch": "main",
                "head_sha": s2,
                "conclusion": "success",
                "jobs": [
                    _job(3, "build: app-a", t0, 0, 2, 30, runner_id=11, run_id=102)
                ],
            }
        ],
        "proof/P1/tags_before": _ls_remote_annotated(
            [("app-a/v0.1.0", _sha("t0"), s0)]
        ),
        "proof/P1/tags_after": _ls_remote_annotated([("app-a/v0.1.0", _sha("t0"), s0)]),
        "proof/P1/releases_before": [{"id": 1, "tag_name": "app-a/v0.1.0"}],
        "proof/P1/releases_after": [{"id": 1, "tag_name": "app-a/v0.1.0"}],
        "proof/P1/deployments_before": [],
        "proof/P1/deployments_after": [],
        # P2
        "proof/P2/compare": {"status": "behind", "ahead_by": 0, "behind_by": 1},
        "proof/P2/runs": [
            {
                "id": 201,
                "event": "push",
                "head_branch": "main",
                "head_sha": s1,
                "conclusion": "success",
                "created_at": _iso(t0, 60),
                "updated_at": _iso(t0, 300),
                "html_url": "https://github.com/developing-today/code/actions/runs/201",
                "artifacts": [
                    {
                        "id": 901,
                        "name": "app-a-bin",
                        "digest": d_a,
                        "created_at": _iso(t0, 140),
                        "workflow_run": {"id": 201, "head_sha": s1},
                    }
                ],
                "jobs": [
                    _job(21, "plan: batch", t0, 60, 65, 80, run_id=201),
                    _job(22, "build: app-a", t0, 80, 85, 140, run_id=201),
                    _job(23, "test: app-a", t0, 140, 145, 200, run_id=201),
                    _job(
                        24,
                        "promote: app-a -> production",
                        t0,
                        200,
                        205,
                        240,
                        run_id=201,
                        steps=[{"name": "Publish release", "conclusion": "success"}],
                    ),
                    _job(25, "verify: app-a", t0, 240, 245, 260, run_id=201),
                ],
            }
        ],
        "proof/P2/tags_before": _ls_remote_annotated(
            [("app-a/v0.1.0", _sha("t0"), s0)]
        ),
        "proof/P2/tags_after": _ls_remote_annotated(
            [("app-a/v0.1.0", _sha("t0"), s0), ("app-a/v0.2.0", _sha("t1"), s1)]
        ),
        "proof/P2/tag_objects": {
            "app-a/v0.2.0": {"message": _attestation("app-a", "0.2.0", s1, run_id=201)}
        },
        "proof/P2/releases_after": [
            {
                "id": 22,
                "tag_name": "app-a/v0.2.0",
                "draft": False,
                "prerelease": False,
                "target_commitish": s1,
                "author": "developing-today-fleet[bot]",
                "html_url": "https://github.com/developing-today/code/releases/tag/app-a/v0.2.0",
                "assets": [
                    {"name": "app-a.tar.gz", "digest": d_a, "state": "uploaded"}
                ],
            }
        ],
        "proof/P2/live_verify": {
            "app-a": {
                "method": "http-version",
                "url": "https://example.invalid/version",
                "expected": s1,
                "observed": s1,
                "http_status": 200,
                "at": _iso(t0, 255),
                "probe": "workflow",
                "agrees": True,
            }
        },
        # P3
        "proof/P3/plan": {
            "dependency_map": dep_map,
            "changed_paths": ["sandbox/lib/core.rs"],
            "selected": ["app-a", "app-b", "app-c", "lib"],
            "affected_reasons": {
                "lib": "sandbox/lib/core.rs",
                "app-a": "dep:lib",
                "app-b": "dep:lib",
                "app-c": "dep:app-b",
            },
        },
        "proof/P3/runs": [
            {
                "id": 301,
                "jobs": [
                    _job(31, "build: lib", t0, 0, 5, 20, run_id=301),
                    _job(32, "build: app-a", t0, 0, 5, 20, run_id=301),
                    _job(33, "build: app-b", t0, 0, 5, 20, run_id=301),
                    _job(34, "build: app-c", t0, 0, 5, 20, run_id=301),
                ],
            }
        ],
        "proof/P3/tags_before": _ls_remote_annotated([]),
        "proof/P3/tags_after": _ls_remote_annotated(
            [("app-a/v0.2.0", _sha("p3a"), s1)]
        ),
        # P4
        "proof/P4/plan": {"blocked": {"app-c": ["app-a"]}},
        "proof/P4/runs": [
            {
                "id": 401,
                "head_sha": s1,
                "conclusion": "failure",
                "jobs": [
                    _job(
                        41,
                        "test: app-a",
                        t0,
                        0,
                        2,
                        10,
                        conclusion="failure",
                        run_id=401,
                    ),
                    _job(
                        42,
                        "promote: app-c -> production",
                        t0,
                        10,
                        10,
                        10,
                        conclusion="skipped",
                        runner_id=None,
                        run_id=401,
                    ),
                    _job(
                        43,
                        "verify: solo",
                        t0,
                        10,
                        12,
                        20,
                        conclusion="success",
                        run_id=401,
                    ),
                ],
            }
        ],
        "proof/P4/check_runs": [
            {"output": {"summary": "Blocked app-c due to failing dependency app-a"}}
        ],
        "proof/P4/tags_before": _ls_remote_annotated([]),
        "proof/P4/tags_after": _ls_remote_annotated([("solo/v0.2.0", _sha("p4s"), s1)]),
        "proof/P4/releases_after": [
            {"id": 40, "tag_name": "solo/v0.2.0", "target_commitish": s1}
        ],
        # P5
        "proof/P5/plan": {
            "selected": ["app-a"],
            "units": {
                "app-a": {
                    "status": "select",
                    "affected_reason": "carry-forward",
                    "base_inputs_ref": s0,
                }
            },
        },
        "proof/P5/runs": [
            {
                "id": 501,
                "head_sha": s2,
                "jobs": [_job(51, "build: app-a", t0, 0, 2, 20, run_id=501)],
            }
        ],
        "proof/P5/tags_before": _ls_remote_annotated(
            [("solo/v0.2.0", _sha("p4s"), s1)]
        ),
        "proof/P5/tags_after": _ls_remote_annotated(
            [("solo/v0.2.0", _sha("p4s"), s1), ("app-a/v0.2.0", _sha("p5a"), s2)]
        ),
        # P6
        "proof/P6/compare": {"status": "ahead", "ahead_by": 1, "behind_by": 0},
        "proof/P6/run_a": {
            "id": 601,
            "head_sha": s1,
            "conclusion": "failure",
            "jobs": [
                _job(61, "build: wrk", t0, 0, 5, 100, run_id=601),
                _job(
                    62,
                    "promote: wrk -> production",
                    t0,
                    100,
                    110,
                    120,
                    conclusion="skipped",
                    runner_id=None,
                    run_id=601,
                ),
            ],
        },
        "proof/P6/run_b": {
            "id": 602,
            "head_sha": s2,
            "conclusion": "success",
            "jobs": [
                _job(63, "build: wrk", t0, 20, 25, 60, run_id=602),
                _job(
                    64,
                    "promote: wrk -> production",
                    t0,
                    60,
                    65,
                    85,
                    conclusion="success",
                    run_id=602,
                ),
            ],
        },
        "proof/P6/tags_after": _ls_remote_annotated([("wrk/v0.2.0", _sha("p6b"), s2)]),
        "proof/P6/live_verify": {"wrk": {"observed": s2, "expected": s2}},
        # P7
        "proof/P7/runs": [
            {
                "id": 701,
                "run_attempt": 2,
                "previous_attempt_url": "https://api.github.com/repos/x/y/actions/runs/701/attempts/1",
            }
        ],
        "proof/P7/evidence_claim": {"noop": True},
        "proof/P7/tags_before": _ls_remote_annotated(
            [("app-a/v0.2.0", _sha("p7t"), s1)]
        ),
        "proof/P7/tags_after": _ls_remote_annotated(
            [("app-a/v0.2.0", _sha("p7t"), s1)]
        ),
        "proof/P7/tags_after_redispatch": _ls_remote_annotated(
            [("app-a/v0.2.0", _sha("p7t"), s1)]
        ),
        "proof/P7/releases_before": [
            {
                "id": 77,
                "tag_name": "app-a/v0.2.0",
                "target_commitish": s1,
                "assets": [{"name": "a.tgz", "digest": d_a}],
            }
        ],
        "proof/P7/releases_after": [
            {
                "id": 77,
                "tag_name": "app-a/v0.2.0",
                "target_commitish": s1,
                "assets": [{"name": "a.tgz", "digest": d_a}],
            }
        ],
        "proof/P7/ledger": [
            {"unit": "app-a", "version": "0.2.0", "sha": s1, "status": "released"}
        ],
        # P8
        "proof/P8/runs": [
            {
                "id": 801,
                "head_sha": s1,
                "created_at": _iso(t0, 100),
                "artifacts": [{"id": 811, "name": "fleet-bin", "digest": d_f1}],
                "jobs": [
                    _job(81, "gate: bootstrap-fetch", t0, 100, 102, 110, run_id=801),
                    _job(82, "build: fleet", t0, 110, 112, 150, run_id=801),
                ],
            }
        ],
        "proof/P8/evidence_claim": {
            "fleet_bootstrap": {
                "version": "fleet/v0.2.0",
                "digest": d_f0,
                "mode": "latest-verified",
            },
            "recorded_fleet": {
                "version": "fleet/v0.2.0",
                "digest": d_f0,
                "mode": "latest-verified",
            },
        },
        "proof/P8/tags_before": _ls_remote_annotated(
            [("fleet/v0.2.0", _sha("f0"), s0)]
        ),
        "proof/P8/tags_after": _ls_remote_annotated(
            [("fleet/v0.2.0", _sha("f0"), s0), ("fleet/v0.3.0", _sha("f1"), s1)]
        ),
        "proof/P8/releases_before": [
            {
                "id": 80,
                "tag_name": "fleet/v0.2.0",
                "published_at": _iso(t0, -3600),
                "assets": [{"name": "fleet", "digest": d_f0}],
            }
        ],
        "proof/P8/releases_after": [
            {
                "id": 81,
                "tag_name": "fleet/v0.3.0",
                "published_at": _iso(t0, 200),
                "assets": [
                    {"name": "fleet", "digest": d_f1, "state": "uploaded"},
                    {
                        "name": "fleet.sha256",
                        "content": d_f1.split(":")[1] + "  fleet\n",
                        "state": "uploaded",
                    },
                ],
            }
        ],
        "proof/P8/recomputed_digests": {"fleet": d_f1},
        # X1
        "proof/X1/runs": [
            {
                "id": 1101,
                "artifacts": [{"id": 1111, "name": "bin-a", "digest": d_a}],
                "jobs": [
                    _job(111, "build: app-a", t0, 0, 2, 10, run_id=1101),
                    _job(
                        112,
                        "promote: app-a -> prerelease",
                        t0,
                        10,
                        12,
                        20,
                        run_id=1101,
                        steps=[
                            {
                                "name": "Upload GitHub release asset",
                                "conclusion": "success",
                            }
                        ],
                    ),
                ],
            }
        ],
        "proof/X1/releases_after": [
            {
                "id": 1120,
                "tag_name": "app-a/v0.2.0-rc.1",
                "draft": False,
                "prerelease": True,
                "assets": [
                    {"name": "app-a.tgz", "digest": d_a, "state": "uploaded"},
                    {
                        "name": "app-a.tgz.sha256",
                        "content": d_a.split(":")[1] + "  app-a.tgz\n",
                        "state": "uploaded",
                    },
                ],
            }
        ],
        # X2
        "proof/X2/compare": {"status": "behind"},
        "proof/X2/runs": [
            {
                "id": 1201,
                "head_branch": "main",
                "head_sha": s1,
                "artifacts": [{"id": 1211, "name": "iac-plan", "digest": d_plan}],
            }
        ],
        "proof/X2/evidence_claim": {
            "iac_summary": {
                "applied_plan_digest": d_plan,
                "destroy": 0,
                "serial_before": 4,
                "serial_after": 5,
                "deployed_sha": s1,
                "post_apply_plan_exit_code": 0,
            }
        },
        # X3
        "proof/X3/runs": [
            {
                "id": 1301,
                "head_branch": "feature/evil",
                "conclusion": "failure",
                "jobs": [
                    _job(
                        131,
                        "gate: main-only-guard",
                        t0,
                        0,
                        2,
                        8,
                        conclusion="failure",
                        run_id=1301,
                    ),
                    _job(
                        132,
                        "promote: app-a -> production",
                        t0,
                        8,
                        8,
                        8,
                        conclusion="skipped",
                        runner_id=None,
                        run_id=1301,
                    ),
                ],
            }
        ],
        "proof/X3/tags_before": _ls_remote_annotated([]),
        "proof/X3/tags_after": _ls_remote_annotated([]),
        "proof/X3/releases_before": [],
        "proof/X3/releases_after": [],
        # X4
        "proof/X4/runs": [
            {
                "id": 1401,
                "conclusion": "success",
                "artifacts": [{"name": "delivery-plan", "digest": d_plan}],
                "jobs": [
                    _job(141, "gate: classify", t0, 0, 1, 5, run_id=1401),
                    _job(142, "plan: batch", t0, 5, 6, 15, run_id=1401),
                    _job(
                        143,
                        "promote: app-a -> production",
                        t0,
                        15,
                        15,
                        15,
                        conclusion="skipped",
                        runner_id=None,
                        run_id=1401,
                    ),
                ],
            }
        ],
        "proof/X4/tags_before": _ls_remote_annotated([]),
        "proof/X4/tags_after": _ls_remote_annotated([]),
        "proof/X4/releases_before": [],
        "proof/X4/releases_after": [],
        # X5
        "proof/X5/plan": {
            "unmapped": ["sandbox/orphan/file.txt"],
            "unmapped_policy": "conservative",
            "selected": ["app-a", "solo"],
            "message": "Unmapped path sandbox/orphan/file.txt triggers conservative selection",
        },
        "proof/X5/runs": [
            {
                "id": 1501,
                "conclusion": "success",
                "jobs": [
                    _job(151, "build: app-a", t0, 0, 2, 10, run_id=1501),
                    _job(152, "build: solo", t0, 0, 2, 10, run_id=1501),
                ],
            }
        ],
        # X6
        "proof/X6/runs": [
            {
                "id": 1601,
                "conclusion": "failure",
                "jobs": [
                    _job(
                        161,
                        "promote: app-a -> production",
                        t0,
                        0,
                        2,
                        8,
                        conclusion="failure",
                        run_id=1601,
                    )
                ],
            }
        ],
        "proof/X6/check_runs": [
            {"output": {"summary": "Refused: stale evidence for sha"}}
        ],
        "proof/X6/tags_before": _ls_remote_annotated([]),
        "proof/X6/tags_after": _ls_remote_annotated([]),
        "proof/X6/releases_before": [],
        "proof/X6/releases_after": [],
        # X7
        "proof/X7/runs": [{"id": 1701, "conclusion": "failure"}],
        "proof/X7/deployments_after": [{"id": 17, "statuses": [{"state": "failure"}]}],
        "proof/X7/ledger": [
            {"unit": "wrk", "version": "0.2.0", "status": "verify_failed"}
        ],
        "proof/X7/fix_forward": {
            "failed_version": "0.2.0",
            "fixed_version": "0.2.1",
            "verified": True,
            "retagged_failed": False,
        },
        # X8
        "proof/X8/runs": [
            {
                "id": 1801,
                "created_at": _iso(t0, 60),
                "updated_at": _iso(t0, 200),
                "jobs": [
                    _job(181, "build: app-a", t0, 60, 70, 110, run_id=1801),
                    _job(182, "test: app-a", t0, 110, 115, 155, run_id=1801),
                    _job(
                        183,
                        "promote: app-a -> production",
                        t0,
                        155,
                        160,
                        180,
                        run_id=1801,
                    ),
                ],
            }
        ],
        "proof/X8/evidence_claim": {
            "timings": {"queue_s": 20, "build_s": 40, "test_s": 40, "deploy_s": 20}
        },
        # X9
        "proof/X9/runs": [
            {
                "id": 1901,
                "conclusion": "success",
                "jobs": [
                    _job(
                        191,
                        "gate: bootstrap",
                        t0,
                        0,
                        2,
                        12,
                        run_id=1901,
                        steps=[
                            {
                                "name": "Fetch GitHub App token via Fleet",
                                "conclusion": "success",
                            }
                        ],
                    )
                ],
            }
        ],
        "proof/X9/workflow_text": {"text": wf_good},
        # X10
        "proof/X10/runs": [
            {
                "id": 2001,
                "head_sha": s2,
                "created_at": _iso(t0, 300),
                "updated_at": _iso(t0, 900),
                "conclusion": "success",
                "jobs": [_job(201, "build: app-a", t0, 300, 310, 880, run_id=2001)],
            }
        ],
        "proof/X10/next_batch_run": {
            "id": 2002,
            "head_sha": s3,
            "conclusion": "success",
            "jobs": [_job(202, "build: app-a", t0, 700, 720, 1100, run_id=2002)],
        },
        "proof/X10/intermediate_runs": [
            {
                "id": 2000,
                "head_sha": s1,
                "jobs": [_job(200, "gate: coalesce", t0, 60, 62, 70, run_id=2000)],
            }
        ],
        # X11
        "proof/X11/no_change_runs": [
            {
                "id": 2101,
                "event": "schedule",
                "jobs": [_job(211, "gate: fallback", t0, 0, 2, 10, run_id=2101)],
            }
        ],
        "proof/X11/recovery_runs": [
            {
                "id": 2102,
                "event": "schedule",
                "jobs": [
                    _job(
                        212,
                        "build: solo",
                        t0,
                        0,
                        2,
                        20,
                        conclusion="success",
                        run_id=2102,
                    )
                ],
            }
        ],
        # X12
        "proof/X12/runs": [
            {
                "id": 2201,
                "artifacts": [
                    {
                        "id": 2211,
                        "name": "app-a-pkg",
                        "digest": d_a,
                        "created_at": _iso(t0, 50),
                        "workflow_run": {"id": 2201},
                    }
                ],
                "jobs": [
                    _job(221, "test: app-a", t0, 30, 32, 60, run_id=2201),
                    _job(
                        222,
                        "promote: app-a -> production",
                        t0,
                        60,
                        65,
                        90,
                        run_id=2201,
                        steps=[
                            {
                                "name": "Download verified artifact",
                                "conclusion": "success",
                            }
                        ],
                    ),
                ],
            }
        ],
        "proof/X12/releases_after": [
            {
                "id": 220,
                "assets": [{"name": "app-a.tgz", "digest": d_a, "state": "uploaded"}],
            }
        ],
        "proof/X12/evidence_claim": {
            "artifact_name": "app-a-pkg",
            "promote_input_digest": d_a,
        },
        # X13
        "proof/X13/tags_after": _ls_remote_annotated(
            [
                ("repo/v0.2.0", _sha("rt1"), s1),
                ("app-a/v0.2.0", _sha("ut1"), s1),
                ("solo/v0.2.0", _sha("ut2"), s1),
            ]
        ),
        "proof/X13/tag_objects": {
            "repo/v0.2.0": {
                "message": _attestation(
                    "repo", "0.2.0", s1, unit_tags=["app-a/v0.2.0", "solo/v0.2.0"]
                )
            },
        },
        # X14
        "proof/X14/workflow_text": {"text": wf_good},
        "proof/X14/releases_after": [
            {"id": 240, "author": "developing-today-fleet[bot]"}
        ],
        "proof/X14/runs": [
            {
                "id": 2401,
                "jobs": [
                    _job(
                        241,
                        "verify: default-token-denied probe",
                        t0,
                        0,
                        2,
                        8,
                        conclusion="success",
                        run_id=2401,
                    )
                ],
            }
        ],
    }
    return manifest, {
        "schema": DE.SNAPSHOT_SCHEMA_VERSION,
        "repo": "developing-today/code",
        "data": data,
        "entries": {},
    }


class TestCLIStrictness(unittest.TestCase):
    """Oracle: no-io-on-usage-error."""

    def _run_with_fake_gh(
        self, argv: list[str]
    ) -> tuple[subprocess.CompletedProcess[str], str]:
        with tempfile.TemporaryDirectory() as tmp:
            log_path = Path(tmp) / "gh.log"
            fake_gh = Path(tmp) / "fake-gh"
            fake_gh.write_text(
                f"#!/usr/bin/env bash\necho \"$*\" >> '{log_path}'\nexit 99\n",
                encoding="utf-8",
            )
            fake_gh.chmod(fake_gh.stat().st_mode | stat.S_IEXEC)
            full_cmd = [sys.executable, "-I", str(SCRIPT_PATH)] + [
                a.replace("__FAKE_GH__", str(fake_gh)) for a in argv
            ]
            proc = subprocess.run(full_cmd, capture_output=True, text=True, check=False)
            logged = log_path.read_text(encoding="utf-8") if log_path.exists() else ""
            return proc, logged

    def test_usage_errors_exit_2_with_no_io(self) -> None:
        bad_cases = [
            [],
            ["bogus"],
            ["collect", "--manifest", "m.json"],  # missing --snapshot-dir
            [
                "collect",
                "--manifest=m.json",
                "--snapshot-dir",
                "s",
            ],  # --opt=value refused
            [
                "collect",
                "--manifest",
                "m.json",
                "--snapshot-dir",
                "s",
                "--gh-bin",
                "__FAKE_GH__",
                "--bogus",
            ],
            [
                "collect",
                "--manifest",
                "m.json",
                "--manifest",
                "m2.json",
                "--snapshot-dir",
                "s",
            ],
            ["collect", "--manifest", "--snapshot-dir", "s"],  # valueless option
            ["collect", "--manifest", "m.json", "--snapshot-dir", "s", "stray-pos"],
            [
                "evaluate",
                "--manifest",
                "m.json",
                "--snapshot-dir",
                "s",
                "--out",
                "o.json",
                "--only",
                "Z9",
            ],
            [
                "evaluate",
                "--manifest",
                "m.json",
                "--snapshot-dir",
                "s",
                "--out",
                "o.json",
                "--sla-seconds",
                "-5",
            ],
            [
                "collect",
                "--manifest",
                "m.json",
                "--snapshot-dir",
                "s",
                "--now",
                "not-a-timestamp",
            ],
        ]
        for argv in bad_cases:
            with self.subTest(argv=argv):
                proc, logged = self._run_with_fake_gh(argv)
                self.assertEqual(proc.returncode, 2, f"stderr={proc.stderr!r}")
                self.assertEqual(logged, "", "no subprocess I/O allowed on usage error")
                self.assertTrue(
                    proc.stderr.strip(), "stderr must name offending argument"
                )


class TestReadOnlyAndRetry(unittest.TestCase):
    """Oracles: get-only, bounded-retry, settle-or-inconclusive."""

    def test_get_only_guard(self) -> None:
        # Oracle: get-only
        DE.validate_gh_readonly_args(
            ["api", "repos/developing-today/code/actions/runs/1"]
        )
        DE.validate_gh_readonly_args(
            ["api", "--paginate", "repos/developing-today/code/actions/runs/1/jobs"]
        )
        DE.validate_gh_readonly_args(
            [
                "api",
                "-H",
                "Accept: application/octet-stream",
                "repos/x/y/releases/assets/1",
            ]
        )
        for bad in (
            ["pr", "create"],
            ["api", "-X", "POST", "repos/x/y/issues"],
            ["api", "-XPOST", "repos/x/y/issues"],
            ["api", "--method=DELETE", "repos/x/y/issues/1"],
            ["api", "-f", "body=hi", "repos/x/y/issues"],
            ["api", "-F", "a=1", "repos/x/y/issues"],
            ["api", "--input", "f.json", "repos/x/y/issues"],
            ["api", "repos/x/y/actions/runs/1/logs"],
            ["api", "repos/x/y/actions/artifacts/1/zip"],
        ):
            with self.subTest(bad=bad):
                with self.assertRaises(DE.ReadOnlyGuardError):
                    DE.validate_gh_readonly_args(bad)
        DE.validate_git_readonly_args(["ls-remote", "--tags", "origin"])
        with self.assertRaises(DE.ReadOnlyGuardError):
            DE.validate_git_readonly_args(["push", "origin", "main"])

    def test_bounded_retry_on_rate_limit(self) -> None:
        # Oracle: bounded-retry
        calls: list[list[str]] = []
        sleeps: list[float] = []
        now = [0.0]
        responses = [
            (1, "", "HTTP 429: API rate limit exceeded\nRetry-After: 3\n"),
            (1, "", "secondary rate limit"),
            (0, '{"ok":true}', ""),
        ]

        def fake_runner(
            cmd: list[str], env: dict[str, str]
        ) -> subprocess.CompletedProcess[str]:
            calls.append(cmd)
            rc, out, err = responses[len(calls) - 1]
            return subprocess.CompletedProcess(cmd, rc, out, err)

        def fake_sleep(dt: float) -> None:
            sleeps.append(dt)
            now[0] += dt

        rc, out, _err, att = DE.fetch_with_retry(
            ["gh", "api", "repos/a/b/branches/main"],
            runner=fake_runner,
            sleep_fn=fake_sleep,
            clock_fn=lambda: now[0],
            rng=random.Random(1),
            max_attempts=4,
            deadline_seconds=60.0,
        )
        self.assertEqual((rc, att, out), (0, 3, '{"ok":true}'))
        self.assertEqual(sleeps[0], 3.0)
        self.assertLessEqual(att, 4)

    def test_bounded_retry_caps_at_max_attempts(self) -> None:
        # Oracle: bounded-retry
        now = [0.0]
        calls = 0

        def always_429(
            cmd: list[str], env: dict[str, str]
        ) -> subprocess.CompletedProcess[str]:
            nonlocal calls
            calls += 1
            return subprocess.CompletedProcess(cmd, 1, "", "HTTP 429: rate limit")

        rc, _out, _err, att = DE.fetch_with_retry(
            ["gh", "api", "repos/a/b/branches/main"],
            runner=always_429,
            sleep_fn=lambda dt: now.__setitem__(0, now[0] + dt),
            clock_fn=lambda: now[0],
            max_attempts=4,
            deadline_seconds=120.0,
        )
        self.assertNotEqual(rc, 0)
        self.assertEqual(att, 4)
        self.assertEqual(calls, 4)

    def test_settle_or_inconclusive(self) -> None:
        # Oracle: settle-or-inconclusive
        now = [0.0]
        seq = [
            (404, None, False, "not found"),
            (200, {"status": "in_progress"}, False, ""),
            (200, {"status": "completed", "v": 1}, True, ""),
            (200, {"status": "completed", "v": 1}, True, ""),
        ]
        idx = [0]

        def fetch_settles() -> tuple[int, Any, bool, str]:
            r = seq[min(idx[0], len(seq) - 1)]
            idx[0] += 1
            return r

        payload, settled, reads, _err = DE.collect_settled(
            fetch_settles,
            settle_seconds=5.0,
            deadline_seconds=120.0,
            sleep_fn=lambda dt: now.__setitem__(0, now[0] + dt),
            clock_fn=lambda: now[0],
        )
        self.assertTrue(settled)
        self.assertEqual(reads, 4)
        self.assertEqual(payload, {"status": "completed", "v": 1})

        # Never settles -> inconclusive (settled=False)
        now[0] = 0.0
        _payload2, settled2, _reads2, _err2 = DE.collect_settled(
            lambda: (200, {"status": "in_progress"}, False, ""),
            settle_seconds=10.0,
            deadline_seconds=25.0,
            sleep_fn=lambda dt: now.__setitem__(0, now[0] + dt),
            clock_fn=lambda: now[0],
        )
        self.assertFalse(settled2)


class TestPropertySuites(unittest.TestCase):
    """Seeded property-based tests (no hypothesis; prints failing seed)."""

    def test_pbt_no_heavy_predicate(self) -> None:
        # Oracle: predicate-definition
        rng = random.Random(DEFAULT_SEED)
        t0 = datetime(2026, 12, 19, 12, 0, 0, tzinfo=timezone.utc)
        for case in range(DEFAULT_CASES):
            gate_dur = rng.randint(1, 150)
            jobs = [
                _job(
                    1,
                    "gate: classify",
                    t0,
                    0,
                    1,
                    1 + gate_dur,
                    runner_id=10,
                    labels=["ubuntu-latest"],
                )
            ]
            for j in range(rng.randint(0, 4)):
                # Skipped jobs with ubuntu-latest labels MUST pass!
                jobs.append(
                    _job(
                        2 + j,
                        f"build: u{j}",
                        t0,
                        0,
                        0,
                        0,
                        conclusion="skipped",
                        runner_id=None,
                        labels=["ubuntu-latest"],
                    )
                )
            ok = DE.check_no_heavy_runner(
                [({"id": case}, jobs)], gate_budget_seconds=180.0
            )
            self.assertTrue(
                ok["ok"], f"seed={DEFAULT_SEED} case={case} unexpected fail: {ok}"
            )

            # Mutate one job to allocate a runner -> MUST flip to fail.
            mutated = copy.deepcopy(jobs)
            mutated.append(
                _job(
                    99,
                    "build: injected",
                    t0,
                    0,
                    1,
                    10,
                    runner_id=777,
                    labels=["ubuntu-latest"],
                )
            )
            bad = DE.check_no_heavy_runner(
                [({"id": case}, mutated)], gate_budget_seconds=180.0
            )
            self.assertFalse(
                bad["ok"], f"seed={DEFAULT_SEED} case={case} mutant escaped"
            )

    def test_pbt_peel_rule(self) -> None:
        # Oracle: peel-rule
        rng = random.Random(DEFAULT_SEED + 1)
        for case in range(DEFAULT_CASES):
            lines: list[str] = []
            expected_annotated: dict[str, tuple[str, str]] = {}
            expected_light: dict[str, str] = {}
            for k in range(rng.randint(1, 8)):
                name = f"u{k}/v0.{case}.{k}"
                if rng.random() < 0.6:
                    tobj = _sha(f"tobj-{case}-{k}")
                    csha = _sha(f"csha-{case}-{k}")
                    lines.append(f"{tobj} refs/tags/{name}")
                    lines.append(f"{csha} refs/tags/{name}^{{}}")
                    expected_annotated[name] = (tobj, csha)
                else:
                    csha = _sha(f"light-{case}-{k}")
                    lines.append(f"{csha} refs/tags/{name}")
                    expected_light[name] = csha
            rng.shuffle(lines)
            parsed = DE.parse_ls_remote_tags("\n".join(lines))
            for name, (tobj, csha) in expected_annotated.items():
                self.assertTrue(
                    parsed[name]["annotated"], f"seed={DEFAULT_SEED} case={case} {name}"
                )
                self.assertEqual(parsed[name]["tag_object"], tobj)
                self.assertEqual(parsed[name]["peeled_commit"], csha)
            for name, csha in expected_light.items():
                self.assertFalse(
                    parsed[name]["annotated"], f"seed={DEFAULT_SEED} case={case} {name}"
                )
                self.assertEqual(parsed[name]["peeled_commit"], csha)

    def test_pbt_timing_buckets(self) -> None:
        # Oracle: interval-reference
        rng = random.Random(DEFAULT_SEED + 2)
        t0 = datetime(2026, 12, 19, 12, 0, 0, tzinfo=timezone.utc)
        for case in range(DEFAULT_CASES):
            exp = {
                "queue_s": 0.0,
                "build_s": 0.0,
                "test_s": 0.0,
                "deploy_s": 0.0,
                "verify_s": 0.0,
            }
            jobs: list[dict[str, Any]] = []
            cur = 0
            for i in range(rng.randint(1, 8)):
                cls = rng.choice(["build", "test", "promote", "verify", "gate", "plan"])
                q = rng.randint(0, 30)
                r = rng.randint(1, 60)
                skipped = rng.random() < 0.3
                if skipped:
                    jobs.append(
                        _job(
                            i + 1, f"{cls}: unit-{i}", t0, cur, cur, cur, runner_id=None
                        )
                    )
                else:
                    jobs.append(
                        _job(
                            i + 1,
                            f"{cls}: unit-{i}",
                            t0,
                            cur,
                            cur + q,
                            cur + q + r,
                            runner_id=100 + i,
                        )
                    )
                    exp["queue_s"] += q
                    if cls in ("build", "test", "verify"):
                        exp[f"{cls}_s"] += r
                    elif cls == "promote":
                        exp["deploy_s"] += r
                cur += q + r
            got = DE.compute_timing_buckets(
                jobs, run_created_at=_iso(t0, 0), run_updated_at=_iso(t0, cur)
            )
            for k, v in exp.items():
                self.assertAlmostEqual(
                    got[k], v, places=3, msg=f"seed={DEFAULT_SEED} case={case} key={k}"
                )
            self.assertTrue(got["invariants_ok"])

    def test_pbt_canonical_determinism(self) -> None:
        # Oracle: canonical-form
        rng = random.Random(DEFAULT_SEED + 3)
        manifest, snap = build_positive_world()
        baseline = DE.evaluate_evidence(manifest, snap)
        base_md = DE.render_markdown(baseline)
        for case in range(25):
            m_shuf = copy.deepcopy(manifest)
            s_shuf = copy.deepcopy(snap)
            rng.shuffle(m_shuf["proofs"])
            for k in ("proof/P1/runs", "proof/P2/runs"):
                if isinstance(s_shuf["data"].get(k), list):
                    rng.shuffle(s_shuf["data"][k])
            ev = DE.evaluate_evidence(m_shuf, s_shuf)
            self.assertEqual(
                ev["index_sha256"],
                baseline["index_sha256"],
                f"seed={DEFAULT_SEED} case={case}",
            )
            self.assertEqual(
                DE.render_markdown(ev), base_md, f"seed={DEFAULT_SEED} case={case}"
            )
        # observation_meta excluded from index_sha256
        with_meta = copy.deepcopy(baseline)
        with_meta["observation_meta"] = {"observed_at": "2099-01-01T00:00:00Z"}
        self.assertEqual(DE.compute_index_sha256(with_meta), baseline["index_sha256"])

    def test_pbt_redaction_injected_set_absent(self) -> None:
        # Oracle: injected-set-absent
        rng = random.Random(DEFAULT_SEED + 4)
        secret_samples = [
            "ghp_" + "A1b2C3d4E5f6G7h8I9j0K1l2M3",
            "github_pat_" + "1234567890_abcdefGHIJKL_9876",
            "AKIA" + "0123456789ABCDEF",
            "xoxb-" + "1234567890-abcdefghij",
            "-----BEGIN RSA PRIVATE KEY-----",
            "Bearer abcdefghijklmnopqrstuvwx1234",
            "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U",
            "bws_1234567890abcdef1234",
            "https://example.invalid/asset?token=supersecretvalue999",
        ]
        env = {"MY_CUSTOM_API_TOKEN": "exact-env-secret-value-xyz"}
        for case, secret in enumerate(secret_samples + ["exact-env-secret-value-xyz"]):
            doc = {"nested": {"arr": ["ok", f"prefix {secret} suffix"]}}
            if rng.random() < 0.5:
                doc = {"url": secret}
            text = json.dumps(doc)
            findings = DE.scan_for_secrets(text, env=env)
            self.assertTrue(
                findings,
                f"seed={DEFAULT_SEED} case={case} failed to detect secret rule",
            )
            with tempfile.TemporaryDirectory() as tmp:
                out = Path(tmp) / "out.json"
                with self.assertRaises(DE.RedactionError):
                    DE.atomic_write_text(out, text, env=env)
                self.assertFalse(
                    out.exists(), "must write nothing on redaction failure"
                )
                # Also verify error message never leaks the secret value itself.
                try:
                    DE.assert_no_secrets(text, "test", env=env)
                except DE.RedactionError as exc:
                    self.assertNotIn(secret, str(exc))

    def test_differential_attestation_vs_deploy_py(self) -> None:
        # Oracle: deploy.py-differential
        s1 = _sha("att1")
        valid = _attestation("app-a", "0.2.0", s1, workflow="my delivery workflow")
        bad_cases = [
            "",
            "no header here",
            _attestation("app-a", "0.2.0", s1, conclusion="failure"),
            _attestation("app-a", "not-semver", s1),
            _attestation("app-a", "0.2.0", "shortsha"),
            valid.replace(
                f"run: my delivery workflow 1001 success {s1}", "run: broken"
            ),
        ]
        p_valid = DE.parse_attestation(valid)
        self.assertIsNotNone(p_valid)
        self.assertEqual(p_valid["runs"][0][0], "my delivery workflow")
        for b in bad_cases:
            self.assertIsNone(DE.parse_attestation(b))

        if DEPLOY_PY_PATH.exists():
            dp = _load_module("deploy_ref", DEPLOY_PY_PATH)
            ref_valid = dp.parse_attestation(valid)
            self.assertEqual(
                {k: p_valid[k] for k in ("app", "version", "commit", "runs")},
                ref_valid,
            )
            for b in bad_cases:
                self.assertEqual(DE.parse_attestation(b), dp.parse_attestation(b))


class TestModelBasedAndMutationWorlds(unittest.TestCase):
    """Oracles: protocol-model, mutant-killed, schema-v1, links-resolve."""

    def test_positive_world_all_22_proofs_pass_and_validate_schema(self) -> None:
        # Oracles: protocol-model, schema-v1
        manifest, snap = build_positive_world()
        ev = DE.evaluate_evidence(manifest, snap)
        for p in ev["proofs"]:
            self.assertEqual(
                p["verdict"],
                "pass",
                f"Proof {p['id']} failed: {json.dumps(p['assertions'], indent=2)}",
            )
        self.assertEqual(ev["overall_verdict"], "pass")
        self.assertEqual(ev["summary"]["total_proofs"], 22)
        self.assertEqual(ev["summary"]["disagreements"], 0)
        errors = DE.validate_schema(ev, SCHEMA)
        self.assertEqual(errors, [], f"schema errors: {errors}")

    def test_x9_missing_secrets_renders_blocked_hands_never_false_pass(self) -> None:
        # Oracle: protocol-model
        manifest, snap = build_positive_world()
        del snap["data"]["repo/actions/secrets"]
        ev = DE.evaluate_evidence(manifest, snap, only=("X9",))
        x9 = ev["proofs"][0]
        self.assertEqual(x9["status"], "blocked-hands")
        self.assertEqual(x9["verdict"], "inconclusive")
        self.assertNotEqual(ev["overall_verdict"], "pass")
        self.assertEqual(ev["summary"]["blocked_hands"], 1)
        md = DE.render_markdown(ev)
        self.assertIn("blocked-hands", md)
        self.assertEqual(DE.validate_schema(ev, SCHEMA), [])

    def test_allowlist_projection_drops_emails_and_tokens(self) -> None:
        # Oracle: injected-set-absent
        tag = DE.project_tag_object(
            {
                "sha": _sha("t"),
                "tag": "app-a/v1.0.0",
                "message": "hello",
                "tagger": {
                    "name": "bot",
                    "email": "secret-email@example.invalid",
                    "date": "2026-12-19T12:00:00Z",
                },
                "object": {
                    "sha": _sha("c"),
                    "type": "commit",
                    "url": "https://api.github.com/ignore",
                },
                "extra_token": "ghp_SHOULD_BE_DROPPED_123456789012",
            }
        )
        self.assertNotIn("email", tag["tagger"])
        self.assertNotIn("extra_token", tag)
        self.assertNotIn("url", tag["object"])

        art = DE.project_artifact(
            {
                "id": 1,
                "name": "pkg",
                "digest": _digest("x"),
                "archive_download_url": "https://api.github.com/secret?token=abc",
                "workflow_run": {
                    "id": 5,
                    "head_sha": _sha("c"),
                    "repository_url": "drop",
                },
            }
        )
        self.assertNotIn("archive_download_url", art)
        self.assertNotIn("repository_url", art["workflow_run"])

    def test_collect_pipeline_with_fake_gh_and_git(self) -> None:
        # Oracles: get-only, canonical-form
        with tempfile.TemporaryDirectory() as tmp:
            td = Path(tmp)
            gh_log = td / "gh.log"
            git_log = td / "git.log"
            fake_gh = td / "fake-gh"
            fake_gh.write_text(
                "#!/usr/bin/env python3\n"
                "import json, sys\n"
                f"open({str(gh_log)!r}, 'a').write(' '.join(sys.argv[1:]) + '\\n')\n"
                "ep = sys.argv[-1]\n"
                "if ep.endswith('/branches/main'):\n"
                "    print(json.dumps({'name':'main','protected':True,'commit':{'sha':'"
                + _sha("m")
                + "'}}))\n"
                "elif ep.endswith('/actions/permissions/workflow'):\n"
                "    print(json.dumps({'default_workflow_permissions':'read','can_approve_pull_request_reviews':False}))\n"
                "elif ep.endswith('/actions/secrets'):\n"
                "    print(json.dumps({'secrets':[{'name':'BWS_ACCESS_TOKEN'},{'name':'OP_SERVICE_ACCOUNT_TOKEN'}]}))\n"
                "elif ep.endswith('/actions/runs/101'):\n"
                "    print(json.dumps({'id':101,'status':'completed','conclusion':'success','head_branch':'main','head_sha':'"
                + _sha("c1")
                + "'}))\n"
                "elif '/actions/runs/101/jobs' in ep:\n"
                "    print(json.dumps({'jobs':[{'id':1,'run_id':101,'name':'gate: classify','status':'completed','conclusion':'success','runner_id':9,'labels':['ubuntu-latest'],'created_at':'2026-12-19T12:00:00Z','started_at':'2026-12-19T12:00:01Z','completed_at':'2026-12-19T12:00:05Z'}]}))\n"
                "elif '/actions/runs/101/artifacts' in ep:\n"
                "    print(json.dumps({'artifacts':[]}))\n"
                "else:\n"
                "    print('{}')\n",
                encoding="utf-8",
            )
            fake_gh.chmod(fake_gh.stat().st_mode | stat.S_IEXEC)
            fake_git = td / "fake-git"
            fake_git.write_text(
                "#!/usr/bin/env bash\n"
                f"echo \"$*\" >> '{git_log}'\n"
                f"echo '{_sha('t1')} refs/tags/app-a/v0.1.0'\n"
                f"echo '{_sha('c1')} refs/tags/app-a/v0.1.0^{{}}'\n",
                encoding="utf-8",
            )
            fake_git.chmod(fake_git.stat().st_mode | stat.S_IEXEC)

            manifest = {
                "schema": "fleet.proof-manifest/v1",
                "repo": "developing-today/code",
                "proofs": [
                    {
                        "id": "P1",
                        "scenario": "noop",
                        "runs": [{"run_id": 101}],
                        "tags": ["app-a/v0.1.0"],
                    }
                ],
            }
            m_path = td / "manifest.json"
            s_dir = td / "snap"
            m_path.write_text(json.dumps(manifest), encoding="utf-8")

            proc = subprocess.run(
                [
                    sys.executable,
                    "-I",
                    str(SCRIPT_PATH),
                    "collect",
                    "--manifest",
                    str(m_path),
                    "--snapshot-dir",
                    str(s_dir),
                    "--gh-bin",
                    str(fake_gh),
                    "--git-bin",
                    str(fake_git),
                    "--settle-seconds",
                    "0",
                    "--deadline-seconds",
                    "10",
                    "--now",
                    "2026-12-19T12:05:00Z",
                ],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(proc.returncode, 0, proc.stderr)
            self.assertTrue((s_dir / "snapshot.json").exists())
            for line in gh_log.read_text(encoding="utf-8").splitlines():
                DE.validate_gh_readonly_args(line.split())
            for line in git_log.read_text(encoding="utf-8").splitlines():
                DE.validate_git_readonly_args(line.split())

    def test_mutation_worlds_kill_every_mutant(self) -> None:
        # Oracle: mutant-killed (each mutant must fail its named assertion)
        mutants = [
            (
                "P1",
                "P1.no-heavy",
                lambda s: s["proof/P1/runs"][0]["jobs"].append(
                    _job(
                        99,
                        "build: heavy",
                        datetime(2026, 12, 19, 12, 0, tzinfo=timezone.utc),
                        0,
                        1,
                        10,
                        runner_id=888,
                    )
                ),
            ),
            (
                "P2",
                "P2.on-main",
                lambda s: s["proof/P2/compare"].__setitem__("status", "diverged"),
            ),
            (
                "P3",
                "P3.selected-set",
                lambda s: s["proof/P3/plan"]["selected"].remove("app-c"),
            ),
            (
                "P4",
                "P4.run-conclusion",
                lambda s: s["proof/P4/runs"][0].__setitem__("conclusion", "success"),
            ),
            (
                "P5",
                "P5.carry-forward",
                lambda s: s["proof/P5/plan"]["units"]["app-a"].__setitem__(
                    "base_inputs_ref", _sha("c1")
                ),
            ),
            (
                "P6",
                "P6.serialized",
                lambda s: s["proof/P6/run_a"]["jobs"][1].update(
                    {
                        "runner_id": 500,
                        "started_at": "2026-12-19T12:01:10Z",
                        "completed_at": "2026-12-19T12:01:30Z",
                    }
                ),
            ),
            (
                "P7",
                "P7.one-release",
                lambda s: s["proof/P7/releases_after"].append(
                    {"id": 78, "tag_name": "app-a/v0.2.0"}
                ),
            ),
            (
                "P8",
                "P8.bootstrap-published-before",
                lambda s: s["proof/P8/releases_before"][0].__setitem__(
                    "published_at", "2026-12-19T13:00:00Z"
                ),
            ),
            (
                "X1",
                "X1.dest-type",
                lambda s: s["proof/X1/runs"][0]["jobs"][1]["steps"].append(
                    {"name": "Install via systemctl", "conclusion": "success"}
                ),
            ),
            (
                "X2",
                "X2.no-destroy",
                lambda s: s["proof/X2/evidence_claim"]["iac_summary"].__setitem__(
                    "destroy", 1
                ),
            ),
            (
                "X3",
                "X3.no-runner-after-guard",
                lambda s: s["proof/X3/runs"][0]["jobs"][1].__setitem__(
                    "runner_id", 444
                ),
            ),
            (
                "X4",
                "X4.no-mint",
                lambda s: s.__setitem__(
                    "proof/X4/tags_after",
                    _ls_remote_annotated([("x/v1.0.0", _sha("x1"), _sha("x2"))]),
                ),
            ),
            (
                "X5",
                "X5.not-silent",
                lambda s: (
                    s["proof/X5/plan"].update(
                        {"selected": [], "unmapped_policy": "skip"}
                    ),
                    s["proof/X5/runs"][0].__setitem__("jobs", []),
                ),
            ),
            (
                "X6",
                "X6.nothing-minted",
                lambda s: s["proof/X6/releases_after"].append(
                    {"id": 999, "tag_name": "app-a/v0.9.9"}
                ),
            ),
            (
                "X7",
                "X7.fix-forward",
                lambda s: s["proof/X7/fix_forward"].__setitem__(
                    "retagged_failed", True
                ),
            ),
            (
                "X8",
                "X8.recomputed",
                lambda s: s["proof/X8/evidence_claim"]["timings"].__setitem__(
                    "build_s", 999
                ),
            ),
            (
                "X9",
                "X9.secret-names",
                lambda s: s["repo/actions/secrets"]["names"].append("EXTRA_SECRET"),
            ),
            (
                "X10",
                "X10.sla",
                lambda s: s["proof/X10/runs"][0].__setitem__(
                    "created_at", "2026-12-19T12:20:00Z"
                ),
            ),
            (
                "X11",
                "X11.no-change-light",
                lambda s: s["proof/X11/no_change_runs"][0]["jobs"].append(
                    _job(
                        99,
                        "build: oops",
                        datetime(2026, 12, 19, 12, 0, tzinfo=timezone.utc),
                        0,
                        1,
                        10,
                        runner_id=555,
                    )
                ),
            ),
            (
                "X12",
                "X12.digest-equal",
                lambda s: s["proof/X12/evidence_claim"].__setitem__(
                    "promote_input_digest", _digest("tampered")
                ),
            ),
            (
                "X13",
                "X13.same-commit",
                lambda s: s.__setitem__(
                    "proof/X13/tags_after",
                    _ls_remote_annotated(
                        [
                            ("repo/v0.2.0", _sha("rt1"), _sha("c1")),
                            ("app-a/v0.2.0", _sha("ut1"), _sha("c9")),
                            ("solo/v0.2.0", _sha("ut2"), _sha("c1")),
                        ]
                    ),
                ),
            ),
            (
                "X14",
                "X14.app-authored",
                lambda s: s["proof/X14/releases_after"][0].__setitem__(
                    "author", "github-actions[bot]"
                ),
            ),
        ]
        for pid, target_assertion, mutate_fn in mutants:
            with self.subTest(proof=pid, target=target_assertion):
                manifest, snap = build_positive_world()
                mutate_fn(snap["data"])
                ev = DE.evaluate_evidence(manifest, snap, only=(pid,))
                p = ev["proofs"][0]
                self.assertEqual(
                    p["verdict"],
                    "fail",
                    f"mutant {pid}/{target_assertion} was NOT killed",
                )
                by_id = {a["id"]: a for a in p["assertions"]}
                self.assertEqual(
                    by_id[target_assertion]["verdict"],
                    "fail",
                    f"expected assertion {target_assertion} to fail, got {by_id[target_assertion]}",
                )

    def test_render_links_and_check_self_hash(self) -> None:
        # Oracles: links-resolve, schema-v1
        manifest, snap = build_positive_world()
        ev = DE.evaluate_evidence(manifest, snap)
        with tempfile.TemporaryDirectory() as tmp:
            td = Path(tmp)
            ev_path = td / "evidence.json"
            md_path = td / "README.md"
            ev_path.write_text(DE.canonical_json(ev, pretty=True), encoding="utf-8")
            md = DE.render_markdown(ev, link_base=".")
            md_path.write_text(md, encoding="utf-8")
            self.assertEqual(DE.verify_markdown_links(md, td), [])

            proc = subprocess.run(
                [
                    sys.executable,
                    "-I",
                    str(SCRIPT_PATH),
                    "check",
                    "--evidence",
                    str(ev_path),
                    "--rendered",
                    str(md_path),
                    "--schema",
                    str(SCHEMA_PATH),
                ],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(proc.returncode, 0, proc.stderr)

            # Hand-edit evidence -> check must reject self-hash mismatch.
            tampered = copy.deepcopy(ev)
            tampered["repo"] = "evil/repo"
            ev_path.write_text(
                DE.canonical_json(tampered, pretty=True), encoding="utf-8"
            )
            proc2 = subprocess.run(
                [
                    sys.executable,
                    "-I",
                    str(SCRIPT_PATH),
                    "check",
                    "--evidence",
                    str(ev_path),
                    "--schema",
                    str(SCHEMA_PATH),
                ],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(proc2.returncode, 1)
            self.assertIn("index_sha256 mismatch", proc2.stderr)

    def test_end_to_end_cli_redaction_exit_4(self) -> None:
        # Oracle: injected-set-absent
        manifest, snap = build_positive_world()
        ev = DE.evaluate_evidence(manifest, snap)
        ev["repo"] = "owner/ghp_ABCDEFGH12345678901234567890"
        with tempfile.TemporaryDirectory() as tmp:
            ev_path = Path(tmp) / "evidence.json"
            ev_path.write_text(DE.canonical_json(ev, pretty=True), encoding="utf-8")
            proc = subprocess.run(
                [
                    sys.executable,
                    "-I",
                    str(SCRIPT_PATH),
                    "check",
                    "--evidence",
                    str(ev_path),
                    "--schema",
                    str(SCHEMA_PATH),
                ],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(proc.returncode, 4, proc.stderr)


def _parse_runner_flags(argv: list[str]) -> tuple[list[str], int, int]:
    global DEFAULT_SEED, DEFAULT_CASES
    rest: list[str] = []
    i = 0
    while i < len(argv):
        if argv[i] == "--seed" and i + 1 < len(argv):
            DEFAULT_SEED = int(argv[i + 1])
            i += 2
        elif argv[i] == "--cases" and i + 1 < len(argv):
            DEFAULT_CASES = int(argv[i + 1])
            i += 2
        else:
            rest.append(argv[i])
            i += 1
    return rest, DEFAULT_SEED, DEFAULT_CASES


if __name__ == "__main__":
    remaining, _s, _c = _parse_runner_flags(sys.argv[1:])
    unittest.main(argv=[sys.argv[0]] + remaining, verbosity=2)
