"""Stdlib-only helper for exercising M2 Python operator scripts (rehost_publish.py,
hosted_seed_fleet.py, verify_rehost_clones.py) against real temporary bare git
repositories and a local filesystem-backed `rclone` shim (no network or credentials).
"""

from __future__ import annotations

import json
import os
import shutil
import stat
import subprocess
import tempfile
from pathlib import Path

GIT_ENV = {
    **os.environ,
    "GIT_AUTHOR_NAME": "E2E M2",
    "GIT_AUTHOR_EMAIL": "e2e-m2@example.invalid",
    "GIT_COMMITTER_NAME": "E2E M2",
    "GIT_COMMITTER_EMAIL": "e2e-m2@example.invalid",
    "GIT_TERMINAL_PROMPT": "0",
}

RCLONE_SHIM = r'''#!/usr/bin/env python3
"""Minimal local-directory rclone shim implementing copyto, cat, lsf, deletefile, lsd."""
import json
import os
import shutil
import sys
from pathlib import Path

STORE = Path(os.environ["RCLONE_SHIM_DIR"])

def resolve_remote(spec: str) -> Path:
    if ":" in spec:
        _, rel = spec.split(":", 1)
        return STORE / rel.lstrip("/")
    return Path(spec)

def main(argv: list[str]) -> int:
    # Strip known global flags before the subcommand
    args = []
    skip_next = False
    for a in argv[1:]:
        if skip_next:
            skip_next = False
            continue
        if a in ("--config", "--transfers", "--checkers", "--retries", "--low-level-retries", "--contimeout", "--timeout", "--log-level"):
            skip_next = True
            continue
        if a.startswith("--"):
            continue
        args.append(a)
    if not args:
        return 2
    cmd = args[0]
    rest = args[1:]
    if cmd == "copyto":
        src, dst = resolve_remote(rest[0]), resolve_remote(rest[1])
        dst.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(src, dst)
        return 0
    if cmd == "cat":
        p = resolve_remote(rest[0])
        if not p.is_file():
            sys.stderr.write(f"not found: {rest[0]}\n")
            return 3
        sys.stdout.buffer.write(p.read_bytes())
        return 0
    if cmd == "lsf":
        p = resolve_remote(rest[0])
        if not p.exists():
            return 0
        if p.is_file():
            print(p.name)
            return 0
        for child in sorted(p.rglob("*")):
            if child.is_file():
                print(child.relative_to(p).as_posix())
        return 0
    if cmd == "deletefile":
        p = resolve_remote(rest[0])
        if p.is_file():
            p.unlink()
        return 0
    if cmd == "delete":
        p = resolve_remote(rest[0])
        if p.is_dir():
            shutil.rmtree(p)
        elif p.is_file():
            p.unlink()
        return 0
    if cmd == "mkdir":
        resolve_remote(rest[0]).mkdir(parents=True, exist_ok=True)
        return 0
    sys.stderr.write(f"unsupported shim rclone command: {cmd}\n")
    return 1

if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
'''


def find_m2_root() -> Path | None:
    env_val = os.environ.get("WORKTREE_M2")
    repo_root = Path(os.environ.get("REPO_ROOT", Path(__file__).resolve().parents[4]))
    candidates = (
        [Path(env_val)]
        if env_val
        else [
            Path("/home/antigravity/developing-today/worktrees/m2-rehost-sync"),
            repo_root.parent / "m2-rehost-sync",
            repo_root,
        ]
    )
    for c in candidates:
        pub = c / "infra/github-backup/bin/rehost_publish.py"
        if pub.is_file() and "include-pull-refs" in pub.read_text(encoding="utf-8"):
            return c
    return None


def git(cwd: Path, *args: str) -> str:
    res = subprocess.run(
        ["git", *args],
        cwd=str(cwd),
        env=GIT_ENV,
        text=True,
        capture_output=True,
        check=True,
    )
    return res.stdout.strip()


def make_rclone_env(base_dir: Path) -> tuple[dict[str, str], Path]:
    shim_bin = base_dir / "shim_bin"
    shim_bin.mkdir(parents=True, exist_ok=True)
    rclone_path = shim_bin / "rclone"
    rclone_path.write_text(RCLONE_SHIM, encoding="utf-8")
    rclone_path.chmod(rclone_path.stat().st_mode | stat.S_IEXEC)
    store = base_dir / "r2_store"
    store.mkdir(parents=True, exist_ok=True)
    env = {
        **GIT_ENV,
        "PATH": f"{shim_bin}:{os.environ.get('PATH', '')}",
        "RCLONE_SHIM_DIR": str(store),
    }
    return env, store


def make_planned_mirror(
    root: Path,
    owner: str,
    repo: str,
    extra_commits: int = 0,
    pull_refs: dict[str, str] | None = None,
) -> tuple[Path, Path, dict[str, str]]:
    """Create a real work repo, bare mirror under root/mirrors/<owner>/<repo>.git, and plan.json."""
    work = root / "work" / f"{owner}_{repo}"
    if not work.exists():
        work.mkdir(parents=True, exist_ok=True)
        git(work, "init", "-b", "main")
        (work / "README.md").write_text(f"# {owner}/{repo}\n", encoding="utf-8")
        git(work, "add", "README.md")
        git(work, "commit", "-m", "initial")
        git(work, "checkout", "-b", "feat/branch-a")
        (work / "a.txt").write_text("branch a\n", encoding="utf-8")
        git(work, "add", "a.txt")
        git(work, "commit", "-m", "branch a commit")
        git(work, "checkout", "main")

    existing = len(list(work.glob("step_*.txt")))
    for i in range(extra_commits):
        idx = existing + i
        (work / f"step_{idx}.txt").write_text(f"step {idx}\n" * 40, encoding="utf-8")
        git(work, "add", f"step_{idx}.txt")
        git(work, "commit", "-m", f"step {idx}")

    main_oid = git(work, "rev-parse", "refs/heads/main")
    feat_oid = git(work, "rev-parse", "refs/heads/feat/branch-a")

    mirror_dir = root / owner / f"{repo}.git"
    if mirror_dir.exists():
        shutil.rmtree(mirror_dir)
    mirror_dir.parent.mkdir(parents=True, exist_ok=True)
    git(root, "clone", "--bare", str(work), str(mirror_dir))

    if pull_refs:
        for pr_num, oid in pull_refs.items():
            git(mirror_dir, "update-ref", f"refs/pull/{pr_num}/head", oid)

    plan_path = root / "plan.json"
    plan = [
        {
            "repo": f"{owner}/{repo}",
            "branch": "main",
            "private": False,
        }
    ]
    plan_path.write_text(json.dumps(plan, indent=2), encoding="utf-8")
    return work, mirror_dir, {"main": main_oid, "feat/branch-a": feat_oid}
