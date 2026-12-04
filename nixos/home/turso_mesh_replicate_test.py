#!/usr/bin/env python3
"""One-shot R2-to-laptop replication tests.

Oracle: after a successful copy the laptop snapshot IDs must equal R2's IDs;
the fake runner records command direction and makes source mutation observable.
"""

import importlib.util
import io
import json
from pathlib import Path
import unittest


SCRIPT = Path(__file__).with_name("turso_mesh_replicate.py")
SPEC = importlib.util.spec_from_file_location("turso_mesh_replicate", SCRIPT)
MODULE = importlib.util.module_from_spec(SPEC)
assert SPEC and SPEC.loader
SPEC.loader.exec_module(MODULE)

ENV = {
    "PATH": "/usr/bin",
    "TURSO_MESH_RESTIC_REPOSITORY": "r2",
    "TURSO_MESH_LAPTOP_REPOSITORY": "laptop",
    "TURSO_MESH_RESTIC_PASSWORD_ENV": "RESTIC_PASSWORD",
    "RESTIC_PASSWORD": "test-password",
}


class FakeRestic:
    def __init__(self):
        self.source = {"a", "b"}
        self.laptop = set()
        self.calls = []

    def __call__(self, argv, **kwargs):
        self.calls.append((argv, kwargs))
        if argv[1] == "copy":
            self.laptop |= self.source
            return type("Result", (), {"returncode": 0, "stdout": "", "stderr": ""})()
        if argv[1] == "snapshots":
            repository = argv[argv.index("--repo") + 1]
            ids = self.source if repository == "r2" else self.laptop
            return type(
                "Result",
                (),
                {
                    "returncode": 0,
                    "stdout": json.dumps([{"id": snapshot_id} for snapshot_id in sorted(ids)]),
                    "stderr": "",
                },
            )()
        return type("Result", (), {"returncode": 2, "stdout": "", "stderr": "unexpected command"})()


class ReplicationTests(unittest.TestCase):
    def test_copy_then_verify_exact_snapshot_sets(self):
        fake = FakeRestic()
        out = io.StringIO()
        err = io.StringIO()

        result = MODULE.main(argv=[], environ=ENV, runner=fake, out=out, err=err)

        self.assertEqual(result, 0, err.getvalue())
        self.assertEqual(
            json.loads(out.getvalue()),
            {"status": "copied", "source": "r2", "target": "laptop", "snapshots": 2},
        )
        copy_argv = fake.calls[0][0]
        self.assertEqual(copy_argv[1:], ["copy", "--from-repo", "r2", "--repo", "laptop"])
        self.assertEqual(fake.source, {"a", "b"})
        self.assertEqual(fake.laptop, fake.source)
        self.assertNotIn("forget", [call[0][1] for call in fake.calls])
        self.assertNotIn("prune", [call[0][1] for call in fake.calls])


if __name__ == "__main__":
    unittest.main()
