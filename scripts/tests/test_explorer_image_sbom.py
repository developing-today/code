"""Exercise the composite generation step without a registry or signing keys."""

import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

import yaml

ROOT = Path(__file__).resolve().parents[2]
ACTION = yaml.safe_load(
    (ROOT / ".github/actions/attest-and-sbom/action.yml").read_text()
)
GENERATE = next(s["run"] for s in ACTION["runs"]["steps"] if s.get("id") == "generate")
DIGEST = "sha256:" + "a" * 64


class ExplorerSbom(unittest.TestCase):
    def test_sbom_attestations_use_pinned_action_for_both_subjects(self):
        # Oracle: both subjects bind the generated SBOM through the exact
        # locked action, preserving the previous wrapper's header limit.
        lock = json.loads((ROOT / ".github/actions-lock.json").read_text())
        pin = lock["actions"]["actions/attest"]["sha"]
        steps = {step.get("id"): step for step in ACTION["runs"]["steps"]}
        for mode, subjects in {
            "path": {"subject-path": "${{ steps.generate.outputs.subject-paths }}"},
            "digest": {
                "subject-name": "${{ inputs.subject-name }}",
                "subject-digest": "${{ inputs.subject-digest }}",
            },
        }.items():
            with self.subTest(mode=mode):
                step = steps[f"attest-sbom-{mode}"]
                self.assertEqual(step["uses"], f"actions/attest@{pin}")
                self.assertEqual(step["if"], f"steps.validate.outputs.mode == '{mode}'")
                self.assertEqual(
                    step["env"]["NODE_OPTIONS"], "--max-http-header-size=32768"
                )
                self.assertEqual(
                    step["with"],
                    {
                        **subjects,
                        "sbom-path": "${{ steps.generate.outputs.attest-sbom-path }}",
                        "push-to-registry": "${{ inputs.push-to-registry }}",
                    },
                )

    def generate(self, size, target="docker:example/image@" + DIGEST):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        syft = self.root / "syft"
        syft.write_text("""#!/usr/bin/env python3
import json, os, sys
source = sys.argv[1] == 'dir:.'
size = 16777217 if source else int(os.environ['SIZE'])
with open(sys.argv[3].split('=', 1)[1], 'w') as f:
    json.dump(dict(packages=[{'name': 'a'}, {'name': 'b'}], padding='x'*size), f)
""")
        syft.chmod(0o755)
        env = dict(
            os.environ,
            MODE="digest",
            INPUT_SUBJECT_NAME="example/image",
            INPUT_SUBJECT_DIGEST=DIGEST,
            INPUT_SBOM_FORMAT="spdx-json",
            INPUT_SBOM_SOURCE=target,
            INCLUDE_SOURCE_INVENTORY="true",
            INPUT_SBOM_OUTPUT_DIR="out",
            GITHUB_OUTPUT="result",
            SIZE=str(size),
            PATH=f"{self.root}:{os.environ['PATH']}",
        )
        return subprocess.run(
            ["bash", "-c", GENERATE],
            cwd=self.root,
            env=env,
            capture_output=True,
            text=True,
        )

    def test_full_source_bound_and_image_packages_preserved(self):
        result = self.generate(0)
        self.assertEqual(result.returncode, 0, result.stderr)
        source = (self.root / "out/source.spdx.json").read_bytes()
        self.assertGreater(len(source), 16777216)
        path = (self.root / "result").read_text().split("attest-sbom-path=")[1].strip()
        image = json.loads((self.root / path).read_bytes())
        self.assertEqual(image["packages"], [{"name": "a"}, {"name": "b"}])
        self.assertIn(hashlib.sha256(source).hexdigest(), image["comment"])

    def test_oversize_image_fails_closed(self):
        result = self.generate(16777217)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("16 MiB", result.stderr)
        self.assertFalse((self.root / "result").exists())

    def test_mutable_tag_rejected(self):
        result = self.generate(0, "docker:example/image:latest")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("digest-pinned", result.stderr)
