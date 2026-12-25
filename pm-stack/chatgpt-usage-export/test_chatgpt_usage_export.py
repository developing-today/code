"""Offline tests for R3 ChatGPT export identity import (#2072/#16909)."""

from __future__ import annotations

import datetime as dt
import json
import os
import random
import subprocess
import sys
import tempfile
import unittest
import zipfile
from argparse import Namespace
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import chatgpt_usage_export as exporter  # noqa: E402

NOW = dt.datetime(2026, 12, 3, 6, 0, tzinfo=dt.timezone.utc)


def assigned(value: int) -> str:
    return f"asg_{value:032x}"


def conversation(conversation_id: str) -> dict:
    return {
        "conversation_id": conversation_id,
        "title": "must not be exported",
        "create_time": 1_796_000_000,
        "update_time": 1_796_000_100,
        "current_node": "node-assistant",
        "mapping": {
            "node-user": {
                "parent": None,
                "message": {
                    "author": {"role": "user"},
                    "create_time": 1_796_000_001,
                    "content": {"parts": ["private message body"]},
                },
            },
            "node-assistant": {
                "parent": "node-user",
                "message": {
                    "author": {"role": "assistant"},
                    "create_time": 1_796_000_002,
                    "metadata": {"model_slug": "gpt-6"},
                    "content": {"parts": ["private assistant body"]},
                },
            },
            "side-branch": {
                "parent": "node-user",
                "message": {
                    "author": {"role": "assistant"},
                    "create_time": 1_796_000_050,
                    "metadata": {"model_slug": "branch-only-model"},
                    "content": {"parts": ["edited side branch"]},
                },
            },
        },
    }


def args(export_root: Path, mapping: Path, out_dir: Path) -> Namespace:
    return Namespace(export_root=export_root, mapping=mapping, out_dir=out_dir)


class ChatGptUsageExportTests(unittest.TestCase):
    def test_zip_import_uses_explicit_assignment_and_drops_message_content(
        self,
    ) -> None:
        with tempfile.TemporaryDirectory(prefix="chatgpt-r3-") as temp:
            root = Path(temp)
            archive_path = root / "weekly-export.zip"
            with zipfile.ZipFile(archive_path, "w") as archive:
                archive.writestr(
                    "conversations.json", json.dumps([conversation("conv-a")])
                )
                archive.writestr("profile.json", json.dumps({"irrelevant": True}))
            os.utime(archive_path, (NOW.timestamp(), NOW.timestamp()))
            mapping_path = root / "mapping.jsonl"
            mapping_path.write_text(
                json.dumps(
                    {
                        "conversation_id": "conv-a",
                        "assigned_session_id": assigned(1),
                        "worker_id": "agent-next-27-local",
                    }
                )
                + "\n",
                encoding="utf-8",
            )
            out_dir = root / "out"

            code, result = exporter.run(
                args(archive_path, mapping_path, out_dir),
                env={"HOME": temp},
                now=NOW,
            )
            _, document = result
            self.assertEqual(code, 0)
            self.assertEqual(document["status"], "ok")
            self.assertEqual(
                document["identityKey"], "conversation_id-to-assigned_session_id"
            )
            self.assertEqual(
                document["sessions"],
                [
                    {
                        "conversationId": "conv-a",
                        "createdAt": "2026-11-30T00:53:20Z",
                        "lastSeenAt": "2026-11-30T00:55:00Z",
                        "models": ["gpt-6"],
                        "messageCount": 2,
                        "assignedSessionId": assigned(1),
                        "workerId": "agent-next-27-local",
                    }
                ],
            )
            self.assertEqual(document["totals"]["tokenUsage"], None)
            exporter.write_document(out_dir, document)
            persisted = (out_dir / "latest.json").read_text(encoding="utf-8")
            self.assertNotIn("private message body", persisted)
            self.assertNotIn("private assistant body", persisted)

    def test_any_unmapped_or_extra_mapping_fails_closed_without_sessions(self) -> None:
        conversations = [
            {"conversationId": "conv-a"},
            {"conversationId": "conv-b"},
        ]
        mapping = {
            "conv-a": {"assignedSessionId": assigned(1), "workerId": "lane-a"},
            "stale-conv": {"assignedSessionId": assigned(2), "workerId": "lane-b"},
        }
        with self.assertRaises(exporter.ImportFailure) as raised:
            exporter.match_conversations(conversations, mapping)
        self.assertEqual(raised.exception.status, "mapping-incomplete")
        self.assertIn("conv-b", raised.exception.detail)
        self.assertIn("stale-conv", raised.exception.detail)

    def test_generated_exact_maps_preserve_every_pair(self) -> None:
        # Property oracle: output conversation IDs equal the export ID set,
        # each assigned ID equals its explicit mapping, and mapping row
        # order cannot change the export's stable order.
        rng = random.Random(2072)
        for case in range(200):
            size = rng.randint(1, 30)
            ids = [f"conv-{case}-{index}" for index in range(size)]
            conversations = [{"conversationId": value} for value in ids]
            mapping_order = list(ids)
            rng.shuffle(mapping_order)
            mapping = {
                value: {
                    "assignedSessionId": assigned(rng.randrange(1, 2**64)),
                    "workerId": f"worker-{rng.randrange(1, 20)}",
                }
                for value in mapping_order
            }
            result = exporter.match_conversations(conversations, mapping)
            self.assertEqual([row["conversationId"] for row in result], ids)
            self.assertEqual({row["conversationId"] for row in result}, set(ids))
            self.assertEqual(len(result), len(ids))
            for row in result:
                expected = mapping[row["conversationId"]]
                self.assertEqual(
                    row["assignedSessionId"], expected["assignedSessionId"]
                )
                self.assertEqual(row["workerId"], expected["workerId"])

    def test_missing_export_is_not_a_successful_empty_reading(self) -> None:
        with tempfile.TemporaryDirectory(prefix="chatgpt-r3-missing-") as temp:
            root = Path(temp)
            code, result = exporter.run(
                args(root / "inbox", root / "mapping.jsonl", root / "out"),
                env={"HOME": temp},
                now=NOW,
            )
            _, document = result
            self.assertEqual(code, exporter.EXIT_CODES["export-missing"])
            self.assertEqual(document["status"], "export-missing")
            self.assertEqual(document["sessions"], [])

    def test_mapping_incomplete_run_writes_no_attributed_sessions(self) -> None:
        with tempfile.TemporaryDirectory(prefix="chatgpt-r3-unmapped-") as temp:
            root = Path(temp)
            archive_path = root / "weekly-export.zip"
            with zipfile.ZipFile(archive_path, "w") as archive:
                archive.writestr(
                    "conversations.json", json.dumps([conversation("conv-a")])
                )
            os.utime(archive_path, (NOW.timestamp(), NOW.timestamp()))
            mapping_path = root / "mapping.jsonl"
            mapping_path.write_text("", encoding="utf-8")
            code, result = exporter.run(
                args(archive_path, mapping_path, root / "out"),
                env={"HOME": temp},
                now=NOW,
            )
            _, document = result
            self.assertEqual(code, exporter.EXIT_CODES["mapping-missing"])
            self.assertEqual(document["status"], "mapping-missing")
            self.assertEqual(document["sessions"], [])

    def test_mapping_validation_requires_the_r1_assigned_id_shape(self) -> None:
        with tempfile.TemporaryDirectory(prefix="chatgpt-r3-map-") as temp:
            mapping_path = Path(temp) / "mapping.jsonl"
            mapping_path.write_text(
                json.dumps(
                    {
                        "conversation_id": "conv-a",
                        "assigned_session_id": "session-not-assigned",
                        "worker_id": "lane-a",
                    }
                )
                + "\n",
                encoding="utf-8",
            )
            with self.assertRaises(exporter.ImportFailure) as raised:
                exporter.read_mapping(mapping_path)
            self.assertEqual(raised.exception.status, "mapping-invalid")

    def test_cli_rejects_unaccounted_flags_before_creating_outputs(self) -> None:
        with tempfile.TemporaryDirectory(prefix="chatgpt-r3-args-") as temp:
            out_dir = Path(temp) / "out"
            script = Path(exporter.__file__).resolve()
            result = subprocess.run(
                [
                    sys.executable,
                    str(script),
                    "--out-dir",
                    str(out_dir),
                    "--unexpected",
                ],
                env={**os.environ, "HOME": temp},
                capture_output=True,
                text=True,
                timeout=5,
                check=False,
            )
            self.assertEqual(result.returncode, 2, result.stderr)
            self.assertFalse(
                out_dir.exists(), "invalid arguments must fail before output creation"
            )


if __name__ == "__main__":
    unittest.main()
