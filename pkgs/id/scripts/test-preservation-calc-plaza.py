#!/usr/bin/env python3
"""Build the archived calculator's Plaza Wasm and replay its saved tape.

Run in the ID development shell with Node on PATH. The Wasm guest and its
adapter are built exclusively from verified archived files; Node and the
checked-out JavaScript runtime are the test host, not archived dependencies.
This test does not provision an offline toolchain or launch a native ID node.
"""
import argparse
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


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--native-host", type=Path, help="also run the trusted id-worlds archived_calc example")
    args = parser.parse_args()
    native_host = args.native_host.resolve(strict=True) if args.native_host else None
    subprocess.run(
        [sys.executable, "-I", str(ID / "scripts/preservation-fixture.py"), "verify", str(FIXTURE)],
        check=True,
    )
    archived_pin = (FIXTURE / "source/pkgs/id/nix/roc-version").read_text(encoding="utf-8").strip()
    roc = os.environ.get("ROC", "roc")
    version = subprocess.check_output([roc, "version"], text=True).strip()
    if version != f"Roc compiler version {archived_pin}":
        raise SystemExit(f"Need archived Roc compiler {archived_pin}, got {version}")
    with tempfile.TemporaryDirectory(prefix="id-calc-plaza-") as scratch:
        source = Path(scratch) / "source"
        shutil.copytree(FIXTURE / "source", source)
        program = source / "pkgs/id/apps/calc-basic/program"
        subprocess.run(["bash", "./build.sh"], cwd=program, check=True)
        subprocess.run(
            ["node", "--input-type=module", "-", str(program / "calc-basic.wasm"),
             str(FIXTURE / "save/calc-basic.snapshot.json"), str(RUNTIME)],
            input=ORACLE, text=True, check=True, cwd=scratch,
        )
        if native_host is not None:
            subprocess.run(
                [str(native_host), str(program / "calc-basic.wasm"),
                 str(FIXTURE / "save/calc-basic.snapshot.json")],
                check=True, cwd=scratch,
            )


if __name__ == "__main__":
    main()
