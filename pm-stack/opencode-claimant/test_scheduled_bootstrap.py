#!/usr/bin/env python3
"""Oracle #20225: execute the installed prompt's exact bootstrap in a real
Git fixture; a dirty primary is neither executed nor cleaned, the fresh fetched
worktree is clean at claimant entry, child status propagates and cleanup is owned.
No live broker, mode file, lock or schedule is touched.
"""

import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]


class ScheduledBootstrap(unittest.TestCase):
    def test_installed_contract_uses_clean_per_fire_tree(self):
        prompt = (ROOT / "pm-stack/opencode-claimant/prompt.md").read_text()
        installer = (ROOT / "pm-stack/opencode-claimant/install.mjs").as_uri()
        generated = subprocess.check_output(
            [
                "node",
                "--input-type=module",
                "-e",
                f"import {{buildTask}} from {json.dumps(installer)}; "
                'import fs from "node:fs"; '
                'console.log(JSON.stringify(buildTask(fs.readFileSync(process.argv[1],"utf8"))))',
                str(ROOT / "pm-stack/opencode-claimant/prompt.md"),
            ],
            text=True,
        )
        self.assertEqual(json.loads(generated)["execution"]["prompt"], prompt)
        match = re.search(r"```python\n(.*?)\n```", prompt, re.S)
        self.assertIsNotNone(
            match, "scheduled prompt must carry an executable clean-worktree bootstrap"
        )
        with tempfile.TemporaryDirectory() as tmp:
            home = Path(tmp)
            repo = home / "git/code"
            repo.mkdir(parents=True)
            env = {
                **os.environ,
                "HOME": tmp,
                "GIT_CONFIG_NOSYSTEM": "1",
                "GIT_AUTHOR_NAME": "fixture",
                "GIT_AUTHOR_EMAIL": "fixture@example.test",
                "GIT_COMMITTER_NAME": "fixture",
                "GIT_COMMITTER_EMAIL": "fixture@example.test",
            }

            def git(*args):
                return subprocess.check_output(
                    ["git", *args], cwd=repo, env=env, text=True
                )

            git("init", "-b", "main")
            (repo / "bin").mkdir()
            for name in ("scratch-worktree.mjs", "home-dir.mjs"):
                shutil.copyfile(ROOT / "bin" / name, repo / "bin" / name)
            scripts = repo / "pm-stack/opencode-claimant"
            scripts.mkdir(parents=True)
            (scripts / "claimant.py").write_text("""import os, pathlib, subprocess, sys
p = pathlib.Path.cwd()
assert p != pathlib.Path.home() / "git/code"
assert not subprocess.check_output(["git", "status", "--porcelain"])
assert sys.dont_write_bytecode
(pathlib.Path.home() / "observed").write_text(str(p) + "\\n" + subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip())
sys.exit(7)
""")
            git("add", "bin", "pm-stack")
            git("commit", "-m", "fixture")
            remote = home / "remote.git"
            git("clone", "--bare", str(repo), str(remote))
            git("remote", "add", "origin", str(remote))
            # Repeated ordinary fires never adopt a prior run's tree.
            (repo / "unrelated-dirt").write_text("do not touch")
            paths = []
            observed_heads = []
            for run in range(2):
                if run:
                    (scripts / "remote-version").write_text("fresh remote commit")
                    git("add", "pm-stack/opencode-claimant/remote-version")
                    git("commit", "-m", "advance remote")
                    git("push", "origin", "main")
                result = subprocess.run(
                    ["python3", "-c", match[1]],
                    cwd=repo,
                    env=env,
                    text=True,
                    capture_output=True,
                )
                self.assertEqual(result.returncode, 7, result.stdout + result.stderr)
                observed_path, observed_head = (
                    (home / "observed").read_text().splitlines()
                )
                paths.append(Path(observed_path))
                observed_heads.append(observed_head)
                self.assertFalse(
                    paths[-1].exists(), "owned clean worktree should be removed"
                )
                self.assertEqual((repo / "unrelated-dirt").read_text(), "do not touch")
            self.assertNotEqual(*paths)
            self.assertEqual(observed_heads[1], git("rev-parse", "HEAD").strip())
            self.assertNotEqual(*observed_heads)


if __name__ == "__main__":
    unittest.main()
