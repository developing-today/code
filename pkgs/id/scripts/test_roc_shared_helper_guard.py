"""Tests for roc_shared_helper_guard.py."""

import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import roc_shared_helper_guard as guard


class SharedHelperGuard(unittest.TestCase):
    def tree(self, files):
        root = Path(tempfile.mkdtemp())
        for rel, text in files.items():
            path = root / rel
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(text, encoding="utf-8")
        return root

    def test_a_pasted_copy_fails_and_names_the_shared_function(self):
        body = guard.CANON["indices"][0]
        root = self.tree({"apps/demo/game/Game.roc": "x = 1\n\n" + body})
        self.assertEqual(
            guard.violations(root),
            [("apps/demo/game/Game.roc", "indices", "RocList.indices")],
        )
        self.assertEqual(guard.main(["--root", str(root)]), 1)

    def test_a_hand_kept_save_note_is_refused(self):
        body = 'snapshot = |model| RocJson.with_field(snapshot_body(model), "notice", RocJson.String(model.notice))\n'
        root = self.tree({"apps/demo/game/Game.roc": body})
        self.assertEqual(
            [name for _, name, _ in guard.violations(root)], ["save_extra_model"]
        )
        shared = 'snapshot = |model| HistorySave.with_note(snapshot_body(model), "notice", model.notice)\n'
        self.assertEqual(
            guard.violations(self.tree({"apps/demo/game/Game.roc": shared})), []
        )

    def test_a_renamed_or_shared_call_passes(self):
        root = self.tree({"apps/demo/game/Game.roc": "spots = RocList.indices(9)\n"})
        self.assertEqual(guard.violations(root), [])
        self.assertEqual(guard.main(["--root", str(root)]), 0)

    def test_an_allowed_copy_passes(self):
        rel = "apps/demo/core/App.roc"
        root = self.tree({rel: guard.CANON["range"][0]})
        saved = dict(guard.ALLOWED)
        guard.ALLOWED[(rel, "range")] = "waiting for its lib alias"
        try:
            self.assertEqual(guard.violations(root), [])
        finally:
            guard.ALLOWED.clear()
            guard.ALLOWED.update(saved)

    def test_named_files_limit_the_scan(self):
        body = guard.CANON["indices"][0]
        root = self.tree(
            {
                "apps/old/core/App.roc": body,
                "apps/new/core/App.roc": "spots = RocList.indices(9)\n",
                "packages/kit/Kit.roc": body,
            }
        )
        self.assertEqual(guard.violations(root, ["apps/new/core/App.roc"]), [])
        self.assertEqual(
            guard.violations(root, [str(root / "packages/kit/Kit.roc"), "README.md"]),
            [],
        )
        self.assertEqual(
            guard.violations(root, [str(root / "apps/old/core/App.roc")]),
            [("apps/old/core/App.roc", "indices", "RocList.indices")],
        )
        self.assertEqual(guard.main(["--root", str(root), "apps/new/core/App.roc"]), 0)
        self.assertEqual(guard.main(["--root", str(root), "apps/old/core/App.roc"]), 1)

    def test_unknown_arguments_exit_two(self):
        with self.assertRaises(SystemExit) as caught:
            guard.main(["--roo", "x"])
        self.assertEqual(caught.exception.code, 2)

    def test_the_repository_has_no_new_copies(self):
        self.assertEqual(guard.violations(guard.ROOT), [])

    def test_a_package_that_depends_on_foundation_cannot_keep_a_copy(self):
        body = guard.PACKAGE_CANON["sat_sub"][0]
        root = self.tree(
            {
                "packages/id-demo/package.roc": 'package [M] { foundation: "../id-foundation/package.roc" }\n',
                "packages/id-demo/M.roc": "M := {}.{}\n\n" + body,
                "packages/id-free/package.roc": "package [M] {}\n",
                "packages/id-free/M.roc": "M := {}.{}\n\n" + body,
            }
        )
        self.assertEqual(
            guard.package_violations(root),
            [("packages/id-demo/M.roc", "sat_sub", "Sat.sub")],
        )
        self.assertEqual(guard.main(["--root", str(root)]), 1)

    def test_repository_packages_hold_no_copies(self):
        self.assertEqual(guard.package_violations(guard.ROOT), [])


if __name__ == "__main__":
    unittest.main()
