"""Oracle: the watchdog reads only D1 and keeps queue failures informational."""

import importlib.util
import io
import json
from pathlib import Path
import subprocess
import unittest
from unittest.mock import patch
import urllib.error


spec = importlib.util.spec_from_file_location(
    "watchdog", Path(__file__).resolve().parents[1] / "fleet-machine-watchdog.py"
)
watchdog = importlib.util.module_from_spec(spec)
spec.loader.exec_module(watchdog)


class QueueRead(unittest.TestCase):
    def setUp(self):
        self.run_secret = self.enterContext(patch.object(watchdog.subprocess, "run"))
        self.run_secret.return_value = subprocess.CompletedProcess([], 0, "fixture\n")
        self.request = self.enterContext(
            patch.object(watchdog.fleet_turso, "open_request")
        )

    def read(self, rows, truncate=False):
        results = [
            {"type": "ok", "response": {"type": "execute", "result": {"rows": rows}}},
            {"type": "ok", "response": {"type": "close"}},
        ]
        response = io.BytesIO(
            json.dumps({"results": results[:1] if truncate else results}).encode()
        )
        response.status = 200
        self.request.return_value = response
        return watchdog.queue_last_done("/bin/fleet")

    def test_only_one_query_to_d1(self):
        row = [{"value": "4"}, {"value": "code"}, {"type": "null"}, {"value": "now"}]
        self.assertEqual(
            self.read([row]),
            (
                {
                    "task_id": "4",
                    "queue": "code",
                    "worker": None,
                    "completed_at": "now",
                },
                None,
            ),
        )
        self.assertEqual(
            self.run_secret.call_args.args[0],
            ["/bin/fleet", "secrets", "get", "turso.fleet-queue-rw-token"],
        )
        self.request.assert_called_once()
        req = self.request.call_args.args[0]
        self.assertEqual(
            req.full_url,
            "https://d1-gateway.developing-today.workers.dev/db/fleet-queue/v2/pipeline",
        )
        self.assertEqual(req.get_header("User-agent"), "fleet-d1-client/1")
        self.assertEqual(req.get_header("Authorization"), "Bearer fixture")
        self.assertIn(
            "WHERE status = 'done'", json.loads(req.data)["requests"][0]["stmt"]["sql"]
        )

    def test_no_secret_no_request(self):
        self.run_secret.side_effect = FileNotFoundError()
        self.assertIsNone(self.read([])[0])
        self.request.assert_not_called()

    def test_no_redirect_or_fallback(self):
        self.request.side_effect = urllib.error.HTTPError(
            "url", 302, "fixture", {}, None
        )
        self.assertEqual(self.read([]), (None, "queue store query failed (HTTP 302)"))
        self.request.assert_called_once()

    def test_empty_and_malformed_responses_are_distinct(self):
        self.assertEqual(self.read([])[1], "queue store holds no done tasks")
        for args in [([], True), ([[{}]], False), (None, False)]:
            self.assertEqual(
                self.read(*args), (None, "invalid queue store pipeline response")
            )


if __name__ == "__main__":
    unittest.main()
