#!/usr/bin/env python3
"""Per-ROM smoke runner for all 40 CC0-1.0 base CHIP-8 cartridges against the real Game.roc VM.

Command-line contract (#3352): strict argparse with no unknown flags or extra
positionals; invalid usage exits 2 before spawning any subprocess or reading files.
Usage:
    smoke_chip8_roms.py [--binary PATH] [--manifest PATH] [--roms-dir PATH] [--json-out PATH] [--steps N]
"""

import argparse
import hashlib
import json
import subprocess
import sys
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[5]
DEFAULT_BINARY = REPO_ROOT / "pkgs/id/apps/chip8/stdio/chip8-stdio"
DEFAULT_MANIFEST = REPO_ROOT / "pkgs/id/apps/chip8/cartridges/manifest.json"
DEFAULT_ROMS_DIR = REPO_ROOT / "pkgs/id/apps/chip8/cartridges/roms"


class StdioVm:
    """Line-oriented driver for the compiled chip8-stdio binary."""

    def __init__(self, binary: Path):
        self.proc = subprocess.Popen(
            [str(binary)],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            bufsize=1,
        )
        ready = self.proc.stdout.readline().strip()
        if not ready.startswith("READY chip8"):
            self.close()
            raise RuntimeError(f"unexpected stdio banner: {ready!r}")

    def send(self, line: str) -> str:
        assert self.proc.stdin is not None and self.proc.stdout is not None
        self.proc.stdin.write(line + "\n")
        self.proc.stdin.flush()
        reply = self.proc.stdout.readline()
        if reply == "":
            stderr = self.proc.stderr.read() if self.proc.stderr else ""
            raise RuntimeError(f"chip8-stdio exited unexpectedly on {line[:48]!r}: {stderr}")
        return reply.rstrip("\r\n")

    def records(self) -> dict:
        raw = self.send("records")
        return json.loads(raw)

    def snapshot(self) -> str:
        return self.send("snapshot")

    def close(self) -> None:
        if self.proc.poll() is None:
            try:
                assert self.proc.stdin is not None
                self.proc.stdin.write("quit\n")
                self.proc.stdin.flush()
            except BrokenPipeError:
                pass
            try:
                self.proc.wait(timeout=3)
            except subprocess.TimeoutExpired:
                self.proc.kill()
                self.proc.wait()


def state_key(rec: dict) -> dict:
    return {
        "pc": rec["pc"],
        "cycles": rec["cycles"],
        "i": rec["i"],
        "sp": rec["sp"],
        "dt": rec["dt"],
        "st": rec["st"],
        "v": rec["v"],
        "lit_pixels": rec["lit_pixels"],
        "halted": rec["halted"],
        "error": rec["error"],
    }


def smoke_one(vm: StdioVm, entry: dict, roms_dir: Path, steps: int) -> dict:
    slug_file = entry["upstreamUrl"].rsplit("/", 1)[-1]
    rom_path = roms_dir / slug_file
    if not rom_path.is_file():
        return {"cartridgeId": entry["cartridgeId"], "ok": False, "reason": f"missing rom file: {slug_file}"}

    rom_bytes = rom_path.read_bytes()
    actual_sha = hashlib.sha256(rom_bytes).hexdigest()
    if actual_sha != entry["sha256"]:
        return {"cartridgeId": entry["cartridgeId"], "ok": False, "reason": "sha256 mismatch"}
    if len(rom_bytes) != entry["sizeBytes"]:
        return {"cartridgeId": entry["cartridgeId"], "ok": False, "reason": "size mismatch"}
    if len(rom_bytes) > 3584:
        return {"cartridgeId": entry["cartridgeId"], "ok": False, "reason": "exceeds 3584 bytes"}

    # 1. Load with pinned metadata.
    load_cmd = json.dumps({
        "kind": "LoadHex",
        "hex": rom_bytes.hex().upper(),
        "id": entry["cartridgeId"],
        "digest": entry["sha256"],
        "profile": "chip8",
        "tickrate": 10,
    }, separators=(",", ":"))
    vm.send(load_cmd)
    rec0 = vm.records()
    if (
        rec0.get("error") is not None
        or rec0.get("pc") != 512
        or rec0.get("cycles") != 0
        or rec0.get("cart_id") != entry["cartridgeId"]
        or rec0.get("cart_digest") != entry["sha256"]
        or rec0.get("cart_profile") != "chip8"
        or rec0.get("running") is not False
        or rec0.get("has_cart") is not True
    ):
        return {"cartridgeId": entry["cartridgeId"], "ok": False, "reason": f"bad post-load state: {rec0}"}

    # 2. Non-destructive refusal of unsupported profiles.
    for prof in ("superchip", "xochip"):
        refuse_cmd = json.dumps({
            "kind": "LoadHex",
            "hex": "00E0",
            "profile": prof,
        }, separators=(",", ":"))
        vm.send(refuse_cmd)
        rr = vm.records()
        if rr.get("error") != "unsupported_profile" or rr.get("cart_id") != entry["cartridgeId"]:
            return {"cartridgeId": entry["cartridgeId"], "ok": False, "reason": f"failed profile refusal for {prof}"}
    # Clear sticky refusal diagnostic via Reset before running the ROM replay check.
    vm.send(json.dumps({"kind": "Reset"}, separators=(",", ":")))

    # 3. Bounded Step + deterministic Reset check.
    vm.send(json.dumps({"kind": "Step", "count": steps}, separators=(",", ":")))
    rec1 = vm.records()
    k1 = state_key(rec1)

    # 4. Snapshot before extra ops.
    snap = vm.snapshot()
    snap_doc = json.loads(snap)
    if snap_doc.get("v_ver") != 2 or snap_doc.get("cart_id") != entry["cartridgeId"]:
        return {"cartridgeId": entry["cartridgeId"], "ok": False, "reason": "bad v2 snapshot header"}

    # 5. Independent Tick (must NOT alter pc or cycles).
    vm.send(json.dumps({"kind": "Tick", "count": 2}, separators=(",", ":")))
    rec_tick = vm.records()
    if rec_tick["pc"] != rec1["pc"] or rec_tick["cycles"] != rec1["cycles"]:
        return {"cartridgeId": entry["cartridgeId"], "ok": False, "reason": "tick altered pc/cycles"}

    # 6. Key press/release + extra step.
    vm.send(json.dumps({"kind": "KeyDown", "key": 5}, separators=(",", ":")))
    vm.send(json.dumps({"kind": "Step", "count": 2}, separators=(",", ":")))
    vm.send(json.dumps({"kind": "KeyUp", "key": 5}, separators=(",", ":")))
    rec_key = vm.records()

    # 7. Restore snapshot and confirm exact state equality with rec1.
    vm.send("restore " + snap)
    rec_restored = vm.records()
    if state_key(rec_restored) != k1:
        return {"cartridgeId": entry["cartridgeId"], "ok": False, "reason": "snapshot restore mismatch"}

    # 8. Reset same ROM and replay exact steps to confirm determinism.
    vm.send(json.dumps({"kind": "Reset"}, separators=(",", ":")))
    rec_reset = vm.records()
    if (
        rec_reset["pc"] != 512
        or rec_reset["cycles"] != 0
        or rec_reset["cart_id"] != entry["cartridgeId"]
        or rec_reset["cart_digest"] != entry["sha256"]
        or rec_reset["has_cart"] is not True
    ):
        return {"cartridgeId": entry["cartridgeId"], "ok": False, "reason": "reset did not reboot pinned ROM"}

    vm.send(json.dumps({"kind": "Step", "count": steps}, separators=(",", ":")))
    rec2 = vm.records()
    if state_key(rec2) != k1:
        return {"cartridgeId": entry["cartridgeId"], "ok": False, "reason": "non-deterministic replay after reset"}

    # 9. Separate Eject clears cart completely.
    vm.send(json.dumps({"kind": "Eject"}, separators=(",", ":")))
    rec_eject = vm.records()
    if (
        rec_eject["has_cart"] is not False
        or rec_eject["cart_id"] != ""
        or rec_eject["cart_digest"] != ""
        or rec_eject["running"] is not False
        or rec_eject["pc"] != 512
        or rec_eject["cycles"] != 0
    ):
        return {"cartridgeId": entry["cartridgeId"], "ok": False, "reason": "eject did not clear cart"}

    return {
        "cartridgeId": entry["cartridgeId"],
        "file": slug_file,
        "sizeBytes": len(rom_bytes),
        "sha256": actual_sha,
        "ok": True,
        "stepsRequested": steps,
        "cycles": rec1["cycles"],
        "pc": rec1["pc"],
        "litPixels": rec1["lit_pixels"],
        "halted": rec1["halted"],
        "haltError": rec1["error"],
        "postKeyCycles": rec_key["cycles"],
        "resetDeterministic": True,
        "snapshotRoundTrip": True,
        "ejectClean": True,
    }


def check_pause_runframe(vm: StdioVm, entry: dict, roms_dir: Path) -> None:
    slug_file = entry["upstreamUrl"].rsplit("/", 1)[-1]
    rom_bytes = (roms_dir / slug_file).read_bytes()
    vm.send(json.dumps({
        "kind": "LoadHex",
        "hex": rom_bytes.hex().upper(),
        "id": entry["cartridgeId"],
        "digest": entry["sha256"],
        "profile": "chip8",
        "tickrate": 8,
    }, separators=(",", ":")))
    r0 = vm.records()
    vm.send(json.dumps({"kind": "RunFrame"}, separators=(",", ":")))
    r_paused = vm.records()
    if r_paused["cycles"] != 0 or r_paused["pc"] != r0["pc"]:
        raise RuntimeError("RunFrame executed while paused")
    vm.send(json.dumps({"kind": "Resume"}, separators=(",", ":")))
    vm.send(json.dumps({"kind": "RunFrame"}, separators=(",", ":")))
    r_run = vm.records()
    if r_run["cycles"] != 8:
        raise RuntimeError(f"Expected 8 cycles on RunFrame with tickrate=8, got {r_run['cycles']}")
    vm.send(json.dumps({"kind": "Pause"}, separators=(",", ":")))
    vm.send(json.dumps({"kind": "RunFrame"}, separators=(",", ":")))
    r_re_paused = vm.records()
    if r_re_paused["cycles"] != 8 or r_re_paused["running"] is not False:
        raise RuntimeError("RunFrame mutated VM after Pause")
    vm.send(json.dumps({"kind": "Eject"}, separators=(",", ":")))


def parse_args(argv: list[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        prog="smoke_chip8_roms.py",
        description="Run all CC0-1.0 base CHIP-8 ROMs through the real chip8-stdio Game.roc VM.",
    )
    parser.add_argument("--binary", type=Path, default=DEFAULT_BINARY)
    parser.add_argument("--manifest", type=Path, default=DEFAULT_MANIFEST)
    parser.add_argument("--roms-dir", type=Path, default=DEFAULT_ROMS_DIR)
    parser.add_argument("--json-out", type=Path, default=None)
    parser.add_argument("--steps", type=int, default=120)
    args = parser.parse_args(argv)
    if args.steps < 1 or args.steps > 10000:
        parser.error("--steps must be between 1 and 10000")
    return args


def main(argv: list[str]) -> int:
    args = parse_args(argv)
    if not args.binary.is_file():
        print(f"error: chip8-stdio binary not found at {args.binary}", file=sys.stderr)
        return 1
    manifest = json.loads(args.manifest.read_text(encoding="utf-8"))
    entries = manifest["cartridges"]
    vm = StdioVm(args.binary)
    try:
        check_pause_runframe(vm, entries[0], args.roms_dir)
        results = [smoke_one(vm, entry, args.roms_dir, args.steps) for entry in entries]
    finally:
        vm.close()

    passed = sum(1 for r in results if r["ok"])
    halted_list = [
        {"cartridgeId": r["cartridgeId"], "error": r["haltError"], "pc": r["pc"], "cycles": r["cycles"]}
        for r in results
        if r["ok"] and r["halted"]
    ]
    report = {
        "total": len(results),
        "passed": passed,
        "failed": len(results) - passed,
        "haltedCount": len(halted_list),
        "halted": halted_list,
        "results": results,
    }
    if args.json_out is not None:
        args.json_out.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")

    print(f"SMOKE {passed}/{len(results)} passed ({len(halted_list)} halted cleanly during {args.steps}-step window)")
    for r in results:
        if not r["ok"]:
            print(f"FAIL {r['cartridgeId']}: {r['reason']}")
    for h in halted_list:
        print(f"INFO halted {h['cartridgeId']}: {h['error']} at pc={h['pc']} cycles={h['cycles']}")
    return 0 if passed == len(results) else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
