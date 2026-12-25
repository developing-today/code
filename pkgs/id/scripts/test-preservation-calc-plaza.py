#!/usr/bin/env python3
"""Build the archived calculator's Plaza Wasm and replay its saved tape.

Run in the ID development shell with Node on PATH. The Wasm guest and its
adapter are built exclusively from verified archived files; Node and the
checked-out JavaScript runtime are the test host, not archived dependencies.
Stage a verified guest with --stage-wasm NEW_FILE and retain its SHA-256.
Later --staged-wasm FILE --sha256 HEX reuses it without a compiler. The replay runs from a detached
directory with a copied saved tape and checked-out runtime. The harness
still needs the verified fixture, Python and Node to prepare that directory.
It does not provision a toolchain, enforce network isolation or launch a node.
"""
import argparse
import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile


ID = Path(__file__).resolve().parents[1]
FIXTURE = ID / "preservation/fixtures/offline-recovery-v1"
RUNTIME = ID / "examples/roc-web-wasm/web/runtime.mjs"

ORACLE = r"""
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { pathToFileURL } from "node:url";

const [, , modulePath, snapshotPath, runtimePath] = process.argv;
const { WebWasmApp } = await import(pathToFileURL(runtimePath));
const module = await WebAssembly.compile(readFileSync(modulePath));
assert.deepEqual(WebAssembly.Module.imports(module), [], "archived guest must not import host capabilities");
const raw = readFileSync(snapshotPath, "utf8");
const original = JSON.parse(raw);

async function open() {
    const instance = await WebAssembly.instantiate(module, {});
    const exports = Object.fromEntries(Object.entries(instance.exports).map(
        ([name, value]) => [name.replace(/^plaza_/, "web_"), value]
    ));
    return new WebWasmApp(exports, exports.web_init(0n));
}

const reference = await open();
reference.update(1, "0.1 + 0.2");
reference.update(1, "m+");
assert.deepEqual(JSON.parse(reference.snapshot()), original, "independent input history matches the saved bytes");

const recovered = await open();
assert.notDeepEqual(JSON.parse(recovered.snapshot()), original, "new guest starts empty");
recovered.restore(raw);
assert.deepEqual(JSON.parse(recovered.snapshot()), original, "compiled guest recovers the entire tape");
assert.deepEqual(recovered.records(), reference.records(), "record parity before the next input");

for (const app of [recovered, reference]) app.update(1, "ans * 3");
const after = JSON.parse(recovered.snapshot());
assert.deepEqual(after, JSON.parse(reference.snapshot()));
assert.deepEqual(recovered.records(), reference.records());
assert.equal(recovered.view(), reference.view());
assert.equal(after.ans, "0.9");
assert.equal(after.mem, "0.3");
assert.equal(after.steps, 3);
assert.deepEqual(after.tape.at(-1), { expr: "ans * 3", result: "0.9" });
assert.equal(readFileSync(snapshotPath, "utf8"), raw, "archive file unchanged");
console.log("ARCHIVED_CALC_PLAZA_WASM_RECOVERY_PASSED");
"""


MAX_GUEST_BYTES = 16 * 1024 * 1024


def read_guest(path: Path) -> bytes:
    if path.is_symlink() or not path.is_file():
        raise SystemExit("Expected a regular Wasm guest file")
    with path.open("rb") as file:
        guest = file.read(MAX_GUEST_BYTES + 1)
    if len(guest) > MAX_GUEST_BYTES or not guest.startswith(b"\x00asm"):
        raise SystemExit("Expected bounded Wasm guest bytes")
    return guest


def stage_guest(path: Path, guest: bytes) -> None:
    # Only a complete, already replayed guest becomes visible; link cannot
    # overwrite a pre-existing file, even if another process creates it first.
    with tempfile.NamedTemporaryFile(dir=path.parent) as staged:
        staged.write(guest)
        staged.flush()
        os.fsync(staged.fileno())
        try:
            os.link(staged.name, path)
        except FileExistsError as error:
            raise SystemExit("Staged guest destination already exists") from error


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--native-host", type=Path, help="also run the trusted id-worlds archived_calc example")
    modes = parser.add_mutually_exclusive_group()
    modes.add_argument("--stage-wasm", type=Path, metavar="NEW_FILE", help="save the built and verified guest and print its SHA-256")
    modes.add_argument("--staged-wasm", type=Path, metavar="FILE", help="replay a previously staged guest without Roc")
    parser.add_argument("--sha256", metavar="HEX", help="independently recorded SHA-256 for --staged-wasm")
    args = parser.parse_args()
    if (args.staged_wasm is None) != (args.sha256 is None):
        parser.error("--staged-wasm and --sha256 must be used together")
    if args.sha256 is not None and (len(args.sha256) != 64 or any(c not in "0123456789abcdefABCDEF" for c in args.sha256)):
        parser.error("--sha256 requires 64 hexadecimal digits")
    native_host = args.native_host.resolve(strict=True) if args.native_host else None
    subprocess.run(
        [sys.executable, "-I", str(ID / "scripts/preservation-fixture.py"), "verify", str(FIXTURE)],
        check=True,
    )
    with tempfile.TemporaryDirectory(prefix="id-calc-plaza-") as scratch:
        if args.staged_wasm is not None:
            guest = read_guest(args.staged_wasm)
            if hashlib.sha256(guest).hexdigest() != args.sha256.lower():
                raise SystemExit("Staged Wasm SHA-256 mismatch")
        else:
            archived_pin = (FIXTURE / "source/pkgs/id/nix/roc-version").read_text(encoding="utf-8").strip()
            roc = os.environ.get("ROC", "roc")
            version = subprocess.check_output([roc, "version"], text=True).strip()
            if version != f"Roc compiler version {archived_pin}":
                raise SystemExit(f"Need archived Roc compiler {archived_pin}, got {version}")
            source = Path(scratch) / "source"
            shutil.copytree(FIXTURE / "source", source)
            program = source / "pkgs/id/apps/calc-basic/program"
            subprocess.run(["bash", "./build.sh"], cwd=program, check=True)
            guest = read_guest(program / "calc-basic.wasm")

        # Replay the same bytes we checked, not a path the caller can replace.
        detached = Path(scratch) / "replay"
        detached.mkdir()
        verified = detached / "verified.wasm"
        verified.write_bytes(guest)
        source_snapshot = FIXTURE / "save/calc-basic.snapshot.json"
        original = source_snapshot.read_bytes()
        snapshot = detached / "snapshot.json"
        snapshot.write_bytes(original)
        shutil.copyfile(RUNTIME, detached / "runtime.mjs")
        (detached / "replay.mjs").write_text(ORACLE, encoding="utf-8")
        # Pass only relative paths from the fresh directory; the replay
        # driver imports the copied runtime, not the repository file.
        subprocess.run(
            ["node", "replay.mjs", verified.name, snapshot.name, "runtime.mjs"],
            check=True, cwd=detached,
        )
        if native_host is not None:
            subprocess.run(
                [str(native_host), verified.name, snapshot.name],
                check=True, cwd=detached,
            )
        if source_snapshot.read_bytes() != original or snapshot.read_bytes() != original:
            raise SystemExit("Calculator recovery changed the saved tape")
        if args.stage_wasm is not None:
            stage_guest(args.stage_wasm, guest)
            print(f"ARCHIVED_CALC_STAGED_SHA256={hashlib.sha256(guest).hexdigest()}")
        elif args.staged_wasm is not None:
            print("ARCHIVED_CALC_STAGED_REPLAY_OK")


if __name__ == "__main__":
    main()
