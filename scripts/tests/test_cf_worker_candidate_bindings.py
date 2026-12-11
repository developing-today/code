#!/usr/bin/env python3
"""Regression corpus for #21970, with no network requests or credentials.

Oracle: exact original uploaded candidates, fetched read-only on 2026-12-11
using Wrangler 4.171.1 `versions view UUID --name WORKER --json`, pass the
UNCHANGED per-Worker verify-version CLI. Fixture projections retain id and
resources.bindings (names/types/resource identifiers); metadata, annotations,
and every plain-text value except the required false flag are omitted.

Metamorphic oracle: removing or changing the type of each required binding,
changing a configured resource identity/flag, or changing the candidate id
must turn acceptance into rejection. This guards against "fixing" a metadata
lookup failure by weakening a binding check.
"""

import copy
import json
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
FIXTURE = Path(__file__).parent / "fixtures/cf-worker-version-21970.json"
CHECKERS = {
    "desktop-commander": "pkgs/desktop-commander/worker/release-version.mjs",
    "developing-today-backup": "infra/github-backup/worker/release-version.mjs",
    "atlas-search": "pkgs/atlas-search/worker/scripts/release-contract.mjs",
}
REQUIRED = {
    "desktop-commander": [
        "ACCESS_CLIENT_ID",
        "ACCESS_CLIENT_SECRET",
        "MACHINE_BEARER",
        "OAUTH_KV",
    ],
    "developing-today-backup": ["DRAIN_BEARER", "GITHUB_WEBHOOK_SECRET", "GHB_EVENTS"],
    "atlas-search": [
        "ACCESS_CLIENT_ID",
        "ACCESS_CLIENT_SECRET",
        "GATE_TOKEN",
        "SERVICE_TOKEN",
        "QUERY_CACHE",
        "HOT_CACHE",
        "HOT_CACHE_ENABLED",
    ],
}


class CandidateBindingCorpusTest(unittest.TestCase):
    def setUp(self):
        self.corpus = json.loads(FIXTURE.read_text())
        self.tmp = tempfile.TemporaryDirectory(prefix="cf-candidate-bindings-")
        self.addCleanup(self.tmp.cleanup)

    def verify(self, worker, payload):
        file = Path(self.tmp.name) / "version.json"
        file.write_text(json.dumps(payload))
        return subprocess.run(
            [
                "node",
                str(ROOT / CHECKERS[worker]),
                "verify-version",
                str(file),
                self.corpus[worker]["id"],
            ],
            text=True,
            capture_output=True,
        )

    def test_original_candidates_pass_without_checker_changes(self):
        for worker, payload in self.corpus.items():
            with self.subTest(worker=worker):
                result = self.verify(worker, payload)
                self.assertEqual(result.returncode, 0, result.stderr)

    def test_each_required_binding_still_fails_closed(self):
        for worker, names in REQUIRED.items():
            for name in names:
                for mutation in ("remove", "wrong-type"):
                    with self.subTest(worker=worker, name=name, mutation=mutation):
                        payload = copy.deepcopy(self.corpus[worker])
                        bindings = payload["resources"]["bindings"]
                        binding = next(b for b in bindings if b["name"] == name)
                        if mutation == "remove":
                            bindings.remove(binding)
                        else:
                            binding["type"] = "wrong-type"
                            # Atlas checks HOT_CACHE_ENABLED's exact text, not its type.
                            if name == "HOT_CACHE_ENABLED":
                                binding["text"] = "true"
                        self.assertNotEqual(self.verify(worker, payload).returncode, 0)

    def test_candidate_and_configured_resource_identities_are_exact(self):
        for worker in CHECKERS:
            with self.subTest(worker=worker, mutation="candidate-id"):
                payload = copy.deepcopy(self.corpus[worker])
                payload["id"] = "00000000-0000-4000-8000-000000000000"
                self.assertNotEqual(self.verify(worker, payload).returncode, 0)
            for name in ("OAUTH_KV", "GHB_EVENTS", "HOT_CACHE"):
                payload = copy.deepcopy(self.corpus[worker])
                matches = [
                    b for b in payload["resources"]["bindings"] if b["name"] == name
                ]
                for binding in matches:
                    with self.subTest(worker=worker, mutation=name):
                        for key in ("id", "database_id", "namespace_id"):
                            if key in binding:
                                binding[key] = "wrong-resource"
                        self.assertNotEqual(self.verify(worker, payload).returncode, 0)


if __name__ == "__main__":
    unittest.main()
