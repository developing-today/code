#!/usr/bin/env python3
"""Unit, contract, real-inventory, and property-based tests for scripts/laptop_converge.py.

Runnable in isolated mode:
    python3 -I scripts/test_laptop_converge.py
"""

from __future__ import annotations

import hashlib
import importlib.util
import json
from pathlib import Path
import random
import subprocess
import sys
import tempfile
import unittest

HERE = Path(__file__).resolve().parent
SCRIPT = HERE / "laptop_converge.py"
REPO_ROOT = HERE.parent
UNITS_JSON = REPO_ROOT / "deploy" / "units.json"

spec = importlib.util.spec_from_file_location("laptop_converge", SCRIPT)
assert spec is not None and spec.loader is not None
lc = importlib.util.module_from_spec(spec)
sys.modules["laptop_converge"] = lc
spec.loader.exec_module(lc)


def sha_of(seed: int) -> str:
    return hashlib.sha1(f"commit-{seed}".encode()).hexdigest()


def digest_of(data: bytes) -> str:
    return f"sha256:{hashlib.sha256(data).hexdigest()}"


class LaptopConvergeTests(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.dir = Path(self.tmp.name)
        self.manifest = self.dir / "manifest.json"
        self.state = self.dir / "state.json"
        self.manifest.write_text(json.dumps({"units": {}}), encoding="utf-8")
        self.state.write_text(json.dumps({"units": {}}), encoding="utf-8")

    def tearDown(self) -> None:
        self.tmp.cleanup()

    def run_cli(self, *args: str) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            ["python3", "-I", str(SCRIPT), *args],
            capture_output=True,
            text=True,
            check=False,
        )

    def test_real_units_json_loads_all_14_laptop_and_3_systemd_set(self) -> None:
        targets = lc.load_targets(UNITS_JSON)
        laptop = [t for t in targets if t.kind == "laptop-service"]
        sets = [t for t in targets if t.kind == "systemd-set"]
        self.assertEqual(
            len(laptop),
            14,
            f"expected 14 laptop-service, got {[t.unit for t in laptop]}",
        )
        self.assertEqual(
            len(sets), 3, f"expected 3 systemd-set, got {[t.unit for t in sets]}"
        )
        self.assertEqual(len(targets), 17)
        self.assertEqual([t.unit for t in targets], sorted(t.unit for t in targets))

    def test_strict_arg_rejection(self) -> None:
        base = [
            "--units-json",
            str(UNITS_JSON),
            "--manifest",
            str(self.manifest),
            "--state",
            str(self.state),
        ]
        bad_cases = [
            [*base, "--unknown"],
            [*base, "--uni", "mcpx-laptop"],  # allow_abbrev=False
            [*base, "--state", str(self.state)],  # duplicate single-value
            [*base, "--format="],  # empty value
            [*base, "stray-positional"],
            [*base, "--dry-run", "--apply"],  # mutually exclusive
            [*base, "--unit", "does-not-exist"],
            [
                *base,
                "--unit",
                "fleet-hosted",
            ],  # worker unit, not laptop-service/systemd-set
            [*base, "--apply"],  # missing --download-dir
        ]
        for argv in bad_cases:
            with self.subTest(argv=argv):
                res = self.run_cli(*argv)
                self.assertEqual(
                    res.returncode, 2, f"stdout={res.stdout} stderr={res.stderr}"
                )

    def test_convergence_decisions(self) -> None:
        c1, c2, c3 = sha_of(1), sha_of(2), sha_of(3)
        d1 = digest_of(b"one")
        d2 = digest_of(b"two")
        targets = lc.load_targets(
            UNITS_JSON,
            unit_filter=[
                "iroh-relay",
                "pm-aggregator",
                "pm-projector",
                "route-proxy",
                "queue-broker",
                "secrets-broker",
                "nixos-amd",
            ],
        )
        manifest = {
            "iroh-relay": {
                "tag": "iroh-relay/v0.1.0",
                "sha": c1,
                "asset_digest": d1,
                "artifact_url": "https://example.invalid/iroh-relay",
            },
            "pm-aggregator": {
                "tag": "pm-aggregator/v0.2.0",
                "sha": c2,
                "asset_digest": d2,
                "artifact_url": "https://example.invalid/pm-aggregator",
                "ancestor_shas": [c1],
            },
            "pm-projector": {
                "tag": "pm-projector/v0.1.0",
                "sha": c1,
                "asset_digest": d1,
                "artifact_url": "https://example.invalid/pm-projector",
            },
            "route-proxy": {
                "tag": "route-proxy/v0.1.0",
                "sha": c2,
                "asset_digest": "sha256:bad",
                "artifact_url": "https://example.invalid/route-proxy",
            },
            "queue-broker": {
                "tag": "queue-broker/v0.1.0",
                "sha": c2,
                "asset_digest": d2,
                "artifact_url": "https://example.invalid/queue-broker",
                "verified": False,
            },
            "secrets-broker": {
                "tag": "secrets-broker/v0.2.0",
                "sha": c2,
                "asset_digest": d2,
                "artifact_url": "https://example.invalid/secrets-broker",
            },
        }
        state = {
            "iroh-relay": {
                "tag": "iroh-relay/v0.1.0",
                "sha": c1,
                "asset_digest": d1,
                "dirty": False,
            },
            "pm-aggregator": {
                "tag": "pm-aggregator/v0.1.0",
                "sha": c1,
                "asset_digest": d1,
                "dirty": False,
            },
            "pm-projector": {
                "tag": "pm-projector/v0.1.0",
                "sha": c2,
                "asset_digest": d2,
                "dirty": False,
            },
            "secrets-broker": {
                "tag": "secrets-broker/v0.1.0-dirty",
                "sha": c1,
                "asset_digest": d1,
                "dirty": True,
            },
        }
        plan = {e.unit: e for e in lc.compute_plan(targets, manifest, state)}
        self.assertEqual(plan["iroh-relay"].action, "up-to-date")
        self.assertEqual(plan["pm-aggregator"].action, "pull-update")
        self.assertEqual(plan["pm-projector"].action, "refuse-stale-sha")
        self.assertEqual(plan["route-proxy"].action, "refuse-unverified-digest")
        self.assertEqual(plan["queue-broker"].action, "refuse-unverified-digest")
        self.assertEqual(plan["secrets-broker"].action, "refuse-dirty-target")
        self.assertEqual(plan["nixos-amd"].action, "no-release")
        _ = c3

    def test_dry_run_default_never_mutates_state_or_runs_apply_cmd(self) -> None:
        art = self.dir / "pm-aggregator-bin"
        art.write_bytes(b"good-binary")
        c1 = sha_of(10)
        d1 = digest_of(b"good-binary")
        self.manifest.write_text(
            json.dumps(
                {
                    "units": {
                        "pm-aggregator": {
                            "tag": "pm-aggregator/v0.1.0",
                            "sha": c1,
                            "asset_digest": d1,
                            "artifact_url": art.as_uri(),
                        }
                    }
                }
            ),
            encoding="utf-8",
        )
        marker = self.dir / "applied"
        apply_cmd = self.dir / "apply.sh"
        apply_cmd.write_text(
            f"#!/usr/bin/env bash\ntouch '{marker}'\n", encoding="utf-8"
        )
        apply_cmd.chmod(0o755)
        before = self.state.read_text(encoding="utf-8")
        res = self.run_cli(
            "--units-json",
            str(UNITS_JSON),
            "--manifest",
            str(self.manifest),
            "--state",
            str(self.state),
            "--unit",
            "pm-aggregator",
            "--apply-cmd",
            str(apply_cmd),
        )
        self.assertEqual(res.returncode, 0, res.stderr)
        data = json.loads(res.stdout)
        self.assertEqual(data["mode"], "dry-run")
        self.assertEqual(data["targets"][0]["action"], "pull-update")
        self.assertFalse(data["targets"][0]["applied"])
        self.assertFalse(marker.exists())
        self.assertEqual(self.state.read_text(encoding="utf-8"), before)

    def test_apply_verifies_sha256_and_is_idempotent(self) -> None:
        art = self.dir / "pm-aggregator-bin"
        art.write_bytes(b"verified-payload")
        c1 = sha_of(20)
        d1 = digest_of(b"verified-payload")
        self.manifest.write_text(
            json.dumps(
                {
                    "units": {
                        "pm-aggregator": {
                            "tag": "pm-aggregator/v0.1.0",
                            "sha": c1,
                            "asset_digest": d1,
                            "artifact_url": art.as_uri(),
                        }
                    }
                }
            ),
            encoding="utf-8",
        )
        log = self.dir / "apply.log"
        apply_cmd = self.dir / "apply.sh"
        apply_cmd.write_text(
            f"#!/usr/bin/env bash\necho \"$*\" >>'{log}'\n", encoding="utf-8"
        )
        apply_cmd.chmod(0o755)
        dl = self.dir / "dl"

        res = self.run_cli(
            "--units-json",
            str(UNITS_JSON),
            "--manifest",
            str(self.manifest),
            "--state",
            str(self.state),
            "--unit",
            "pm-aggregator",
            "--apply",
            "--download-dir",
            str(dl),
            "--apply-cmd",
            str(apply_cmd),
        )
        self.assertEqual(res.returncode, 0, res.stdout + res.stderr)
        self.assertTrue(log.exists())
        self.assertIn("--unit pm-aggregator", log.read_text(encoding="utf-8"))

        # Re-run: now idempotently up-to-date and apply-cmd is NOT called again.
        log.unlink()
        res2 = self.run_cli(
            "--units-json",
            str(UNITS_JSON),
            "--manifest",
            str(self.manifest),
            "--state",
            str(self.state),
            "--unit",
            "pm-aggregator",
            "--apply",
            "--download-dir",
            str(dl),
            "--apply-cmd",
            str(apply_cmd),
        )
        self.assertEqual(res2.returncode, 0, res2.stdout + res2.stderr)
        data2 = json.loads(res2.stdout)
        self.assertEqual(data2["targets"][0]["action"], "up-to-date")
        self.assertFalse(log.exists())

    def test_apply_refuses_tampered_artifact_bytes(self) -> None:
        art = self.dir / "pm-aggregator-bin"
        art.write_bytes(b"TAMPERED-bytes")
        c1 = sha_of(30)
        expected_digest = digest_of(b"original-bytes")
        self.manifest.write_text(
            json.dumps(
                {
                    "units": {
                        "pm-aggregator": {
                            "tag": "pm-aggregator/v0.1.0",
                            "sha": c1,
                            "asset_digest": expected_digest,
                            "artifact_url": art.as_uri(),
                        }
                    }
                }
            ),
            encoding="utf-8",
        )
        marker = self.dir / "should-not-exist"
        apply_cmd = self.dir / "apply.sh"
        apply_cmd.write_text(
            f"#!/usr/bin/env bash\ntouch '{marker}'\n", encoding="utf-8"
        )
        apply_cmd.chmod(0o755)
        dl = self.dir / "dl"
        before_state = self.state.read_text(encoding="utf-8")

        res = self.run_cli(
            "--units-json",
            str(UNITS_JSON),
            "--manifest",
            str(self.manifest),
            "--state",
            str(self.state),
            "--unit",
            "pm-aggregator",
            "--apply",
            "--download-dir",
            str(dl),
            "--apply-cmd",
            str(apply_cmd),
        )
        self.assertEqual(res.returncode, 3, res.stdout + res.stderr)
        data = json.loads(res.stdout)
        self.assertEqual(data["targets"][0]["action"], "refuse-unverified-digest")
        self.assertFalse(data["targets"][0]["applied"])
        self.assertFalse(marker.exists())
        self.assertEqual(self.state.read_text(encoding="utf-8"), before_state)
        self.assertEqual(list(dl.glob("*.tmp")), [])

    def test_pbt_determinism_idempotence_and_safety_invariants(self) -> None:
        """Seeded property-based oracle tests (pure stdlib)."""
        rng = random.Random(20261219)
        all_targets = lc.load_targets(UNITS_JSON)

        for trial in range(40):
            # Build random linear history H0 -> H1 -> H2 -> H3 plus divergent fork D.
            hist = [sha_of(trial * 10 + i) for i in range(4)]
            fork = sha_of(trial * 10 + 9)
            manifest: dict[str, dict] = {}
            state: dict[str, dict] = {}
            for t in all_targets:
                mode = rng.choice(
                    [
                        "fresh",
                        "same",
                        "forward",
                        "stale",
                        "fork",
                        "dirty",
                        "bad_digest",
                        "missing",
                    ]
                )
                if mode == "missing":
                    continue
                target_idx = rng.randint(1, 3)
                t_sha = hist[target_idx]
                t_dig = digest_of(f"{t.unit}:{t_sha}".encode())
                entry = {
                    "tag": f"{t.unit}/v0.1.{target_idx}",
                    "sha": t_sha,
                    "asset_digest": t_dig,
                    "artifact_url": f"https://example.invalid/{t.unit}",
                    "ancestor_shas": hist[:target_idx],
                }
                if mode == "bad_digest":
                    hex_part = list(t_dig.split(":")[1])
                    idx = rng.randrange(len(hex_part))
                    hex_part[idx] = "0" if hex_part[idx] != "0" else "1"
                    entry["asset_digest"] = "sha256:" + "".join(hex_part)
                    state[t.unit] = {
                        "tag": f"{t.unit}/v0.1.{target_idx}",
                        "sha": t_sha,
                        "asset_digest": t_dig,
                        "dirty": False,
                    }
                elif mode == "same":
                    state[t.unit] = {
                        "tag": f"{t.unit}/v0.1.{target_idx}",
                        "sha": t_sha,
                        "asset_digest": t_dig,
                        "dirty": False,
                    }
                elif mode == "forward":
                    prev_idx = rng.randint(0, target_idx - 1)
                    prev_sha = hist[prev_idx]
                    state[t.unit] = {
                        "tag": f"{t.unit}/v0.1.{prev_idx}",
                        "sha": prev_sha,
                        "asset_digest": digest_of(prev_sha.encode()),
                        "dirty": False,
                    }
                elif mode == "stale":
                    newer_idx = rng.randint(target_idx, 3)
                    if newer_idx == target_idx:
                        entry["sha"] = hist[0]
                        entry["ancestor_shas"] = []
                        state[t.unit] = {
                            "tag": f"{t.unit}/v0.1.3",
                            "sha": hist[3],
                            "asset_digest": digest_of(hist[3].encode()),
                            "dirty": False,
                        }
                    else:
                        state[t.unit] = {
                            "tag": f"{t.unit}/v0.1.{newer_idx}",
                            "sha": hist[newer_idx],
                            "asset_digest": digest_of(hist[newer_idx].encode()),
                            "dirty": False,
                        }
                elif mode == "fork":
                    state[t.unit] = {
                        "tag": f"{t.unit}/v0.1.9",
                        "sha": fork,
                        "asset_digest": digest_of(fork.encode()),
                        "dirty": False,
                    }
                elif mode == "dirty":
                    state[t.unit] = {
                        "tag": f"{t.unit}/v0.1.0",
                        "sha": hist[0],
                        "asset_digest": digest_of(hist[0].encode()),
                        "dirty": True,
                    }
                manifest[t.unit] = entry

            # Oracle 1: order independence under shuffled target list.
            shuffled = list(all_targets)
            rng.shuffle(shuffled)
            plan_a = lc.compute_plan(all_targets, manifest, state)
            plan_b = lc.compute_plan(shuffled, manifest, state)
            self.assertEqual(plan_a, plan_b)

            # Oracle 2: monotonic SHA + dirty protection + bad-digest refusal invariants.
            for e in plan_a:
                if (
                    e.installed_sha is not None
                    and e.target_sha is not None
                    and e.installed_sha != e.target_sha
                ):
                    anc = manifest[e.unit].get("ancestor_shas", [])
                    if e.installed_sha not in anc:
                        self.assertNotEqual(
                            e.action, "pull-update", f"monotonic violated: {e}"
                        )
                if (state.get(e.unit) or {}).get("dirty"):
                    self.assertNotEqual(
                        e.action, "pull-update", f"dirty protection violated: {e}"
                    )
                if (
                    e.unit in manifest
                    and e.installed_sha == e.target_sha
                    and e.installed_digest != e.target_digest
                ):
                    self.assertEqual(
                        e.action,
                        "refuse-unverified-digest",
                        f"digest conflict violated: {e}",
                    )

            # Oracle 3: idempotence after applying pull-update entries.
            next_state = {k: dict(v) for k, v in state.items()}
            applied_units = set()
            for e in plan_a:
                if e.action == "pull-update":
                    next_state[e.unit] = {
                        "tag": e.target_tag,
                        "sha": e.target_sha,
                        "asset_digest": e.target_digest,
                        "dirty": False,
                    }
                    applied_units.add(e.unit)
            replan = lc.compute_plan(all_targets, manifest, next_state)
            for e in replan:
                self.assertNotEqual(e.action, "pull-update", f"not idempotent: {e}")
                if e.unit in applied_units:
                    self.assertEqual(e.action, "up-to-date")


if __name__ == "__main__":
    unittest.main()
