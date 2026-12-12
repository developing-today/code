#!/usr/bin/env python3
"""Exercise the archived calc-basic guest and snapshot on its pinned Roc compiler.

Run inside the ID development shell. This proves the guest replay and record
projection only: it does not launch ID, test WASM hosting, or populate an
offline compiler/dependency cache.
"""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile


SCRIPTS = Path(__file__).resolve().parent
FIXTURE = SCRIPTS.parent / "preservation" / "fixtures" / "offline-recovery-v1"
APP = Path("pkgs/id/apps/calc-basic/core")
ROC_GUEST_ORACLE = r"""
expect {
    restored = App.program.restore(__ARCHIVED_SNAPSHOT__)
    replayed = App.program.update(restored, 1, "ans * 3")
    separate = App.program.update(App.program.init(0), 1, "(1 + 2) * 3")
    exported = App.program.records(replayed)
    restored.steps == 2
    and restored.ans == 0.3
    and restored.mem == 0.3
    and List.len(restored.tape) == 1
    and replayed.steps == 3
    and replayed.ans == 0.9
    and replayed.mem == 0.3
    and List.len(replayed.tape) == 2
    and separate.ans == 9.0
    and Str.contains(exported, "\"ans\":\"0.9\"")
    and Str.contains(exported, "\"mem\":\"0.3\"")
    and Str.contains(exported, "ans * 3")
}
"""


def main() -> None:
    subprocess.run(
        [sys.executable, "-I", str(SCRIPTS / "preservation-fixture.py"), "verify", str(FIXTURE)],
        check=True,
    )
    roc = os.environ.get("ROC", "roc")
    archived_pin = (FIXTURE / "source/pkgs/id/nix/roc-version").read_text(encoding="utf-8").strip()
    version = subprocess.check_output([roc, "version"], text=True).strip()
    if version != f"Roc compiler version {archived_pin}":
        raise SystemExit(f"Need archived Roc compiler {archived_pin}, got {version}")
    snapshot = (FIXTURE / "save" / "calc-basic.snapshot.json").read_bytes().decode("ascii")
    if "$" in snapshot or any(ord(c) < 32 and c not in "\r\n\t" for c in snapshot):
        raise SystemExit("Unexpected character in archived snapshot")
    oracle = ROC_GUEST_ORACLE.replace("__ARCHIVED_SNAPSHOT__", json.dumps(snapshot))
    with tempfile.TemporaryDirectory(prefix="id-calc-archive-") as scratch:
        source = Path(scratch) / "source"
        shutil.copytree(FIXTURE / "source", source)
        core = source / APP
        with (core / "App.roc").open("a", encoding="utf-8") as staged:
            staged.write("\n" + oracle)
        subprocess.run([roc, "test", "main.roc"], cwd=core, check=True)
    print("ARCHIVED_CALC_GUEST_REPLAY_PASSED")


if __name__ == "__main__":
    main()
