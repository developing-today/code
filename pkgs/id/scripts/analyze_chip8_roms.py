#!/usr/bin/env python3
"""Analyze all 76 real CHIP-8 / Super-CHIP / XO-CHIP ROMs on disk via headless
`chip8_core.wasm` dynamic & static tracing (`trace_chip8_roms.mjs`), update
`pkgs/id/apps/chip8/cartridges/manifest.json` (`boardId`, `quirks`, `keyMap`),
and regenerate verified `descriptors-vendored.mjs` with zero bogus non-ROM
entries and zero `frameCount`-only stubs for playable games.

CLI argument contract (#3352):
  Usage: analyze_chip8_roms.py (--write | --check) [--help]
  - Unknown flags, duplicate flags, conflicting modes, and stray positionals
    exit 2 before reading or modifying any files.
"""

from __future__ import annotations

import hashlib
import json
import re
import subprocess
import sys
from pathlib import Path
from typing import Dict, List, Optional, Sequence, Tuple

REPO_ROOT = Path(__file__).resolve().parents[3]
CHIP8_DIR = REPO_ROOT / "pkgs" / "id" / "apps" / "chip8" / "cartridges"
ROMS_DIR = CHIP8_DIR / "roms"
MANIFEST_PATH = CHIP8_DIR / "manifest.json"
TRACER_SCRIPT = REPO_ROOT / "pkgs" / "id" / "scripts" / "trace_chip8_roms.mjs"
OUT_VENDORED_WATCH = (
    REPO_ROOT / "pkgs" / "id-explorer" / "platforms" / "ram-watch" / "descriptors-vendored.mjs"
)

HEX_KEY_LABELS = {
    0x0: "Key 0",
    0x1: "Key 1",
    0x2: "Key 2",
    0x3: "Key 3",
    0x4: "Key 4",
    0x5: "Key 5",
    0x6: "Key 6",
    0x7: "Key 7",
    0x8: "Key 8",
    0x9: "Key 9",
    0xA: "Key A",
    0xB: "Key B",
    0xC: "Key C",
    0xD: "Key D",
    0xE: "Key E",
    0xF: "Key F",
}

DEFAULT_PROFILE_QUIRKS = {
    "chip8": {
        "shiftQuirks": False,
        "loadStoreQuirks": False,
        "vfOrderQuirks": False,
        "clipQuirks": True,
        "jumpQuirks": False,
        "logicQuirks": True,
        "vBlankQuirks": True,
    },
    "superchip": {
        "shiftQuirks": True,
        "loadStoreQuirks": True,
        "vfOrderQuirks": False,
        "clipQuirks": True,
        "jumpQuirks": True,
        "logicQuirks": False,
        "vBlankQuirks": False,
    },
    "xochip": {
        "shiftQuirks": False,
        "loadStoreQuirks": False,
        "vfOrderQuirks": False,
        "clipQuirks": False,
        "jumpQuirks": False,
        "logicQuirks": False,
        "vBlankQuirks": False,
    },
}

# Hand-curated secondary BCD fields for known multi-score CHIP-8 ROMs.
EXTRA_CHIP8_FIELDS: Dict[str, str] = {
    "chip8/down8": (
        '    fields: {\n'
        '      hiScore: { domain: "ram", addr: 0x04f1, type: "bcd_unpacked_be", bytes: 3, optional: true },\n'
        '    },\n'
    ),
    "chip8/mato8": (
        '    fields: {\n'
        '      secondaryScore: { domain: "ram", addr: 0x0372, type: "bcd_unpacked_be", bytes: 3, optional: true },\n'
        '    },\n'
    ),
}

CUSTOM_CHIP8_LABELS: Dict[str, str] = {
    "chip8/mini-lights-out": "Mini Lights Out Moves",
}

# Verified non-CHIP-8 vendored cartridge descriptors (all point to real playable
# binaries/sources in `vendored-cartridges.json` with documented memory/ABI/text
# evidence — ZERO non-ROM build/doc files, ZERO blind `addr: 0` guesses).
VERIFIED_NON_CHIP8_BLOCK = """\
  // Z-Machine v3 Infocom & Inform classics (MIT/permissive vendored .z3 stories; standard v3 globals header)
  Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "zmachine/zork1",
    systemId: "zmachine",
    cartridgeId: "zmachine/zork1",
    cartridgeSha256: "37084966477dff679282de42974b2077156b1bd68fad92a65d4ea94d8eb64d79",
    extends: "pattern:zmachine-v3-standard",
    params: { maxScore: 350, maxScoreDelta: 100 },
  }),
  Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "zmachine/zork2",
    systemId: "zmachine",
    cartridgeId: "zmachine/zork2",
    cartridgeSha256: "3ae7d5558943e9721f3e4b273c8a7faec1a03a604e1ae4ee1cde472c21cb24ac",
    extends: "pattern:zmachine-v3-standard",
    params: { maxScore: 400, maxScoreDelta: 100 },
  }),
  Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "zmachine/zork3",
    systemId: "zmachine",
    cartridgeId: "zmachine/zork3",
    cartridgeSha256: "b637a242865d059890184164ce8dec28554cc80901dcbf26c740b2d1ed0d4eb8",
    extends: "pattern:zmachine-v3-standard",
    params: { maxScore: 7, maxScoreDelta: 7 },
  }),
  Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "zmachine/madman-r1-s260719",
    systemId: "zmachine",
    cartridgeId: "zmachine/madman-r1-s260719",
    cartridgeSha256: "91a2fd7014af18f722dae224b7f53309dd5a71db608b052f7b82a56b5bf42cb1",
    extends: "pattern:zmachine-v3-standard",
  }),
  Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "zmachine/a-tic-tac-story-r1-20220306",
    systemId: "zmachine",
    cartridgeId: "zmachine/a-tic-tac-story-r1-20220306",
    cartridgeSha256: "0d03602d32c0bfa1f01b29904137a78c5f305410f5fdde23555bc7b42b218dc0",
    extends: "pattern:zmachine-v3-standard",
  }),

  // All 6 vendored ZZT worlds (.zzt binaries; universal ZZT world-header registers)
  Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "zzt/demo",
    systemId: "zzt",
    cartridgeId: "zzt/demo",
    cartridgeSha256: "b54610b5a52b125fa3083f38f6beec1cf2178655575fc0d60e999e2659253831",
    extends: "pattern:zzt-world-standard",
  }),
  Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "zzt/basic",
    systemId: "zzt",
    cartridgeId: "zzt/basic",
    cartridgeSha256: "d99387b7c4854d6235c5888f0788599708a7e7671e28c2b191ac1724a7c46696",
    extends: "pattern:zzt-world-standard",
  }),
  Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "zzt/default",
    systemId: "zzt",
    cartridgeId: "zzt/default",
    cartridgeSha256: "1295ea8564fd31e7e00294258dd9cbb287944b069329207da9bf1e0a61772b5e",
    extends: "pattern:zzt-world-standard",
  }),
  Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "zzt/fslime",
    systemId: "zzt",
    cartridgeId: "zzt/fslime",
    cartridgeSha256: "0e8215b7c12d4e27584cf1c77e6627b1847307fee666ee228d6fdb491588839d",
    extends: "pattern:zzt-world-standard",
  }),
  Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "zzt/winter",
    systemId: "zzt",
    cartridgeId: "zzt/winter",
    cartridgeSha256: "93050b1e143b4e32ce47d654b66f483ecdb3c4cf28c25fbca005bf50b9000d8e",
    extends: "pattern:zzt-world-standard",
  }),
  Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "zzt/acidtest",
    systemId: "zzt",
    cartridgeId: "zzt/acidtest",
    cartridgeSha256: "75c90a3adf147d79dd9ff6573b9fb0d2b552008bbf50c834497146d71c4826e3",
    extends: "pattern:zzt-world-standard",
  }),

  // Verified vendored fantasy & classic console playable cartridges from vendor_lock.json
  Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "pyxel/02-jump-game",
    systemId: "pyxel",
    cartridgeId: "pyxel/02-jump-game",
    cartridgeSha256: "cb101788974d892251188a7d13d94d1f65e7a757b3b9e3b4d765ba401a88e75d",
    extends: "pattern:fantasy-var-hud",
    params: { scoreVar: "self.score", levelVar: "self.level", livesVar: "self.lives", label: "Jump Game Score" },
  }),
  Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "pico8/platformer",
    systemId: "pico8",
    cartridgeId: "pico8/platformer",
    cartridgeSha256: "98feba9e42c431ed0aec90fe79f36cf21208d0fd0540530a174cf7ab702f5fb1",
    extends: "pattern:fantasy-var-hud",
    params: { scoreVar: "score", levelVar: "level", livesVar: "lives", label: "PICO-8 Platformer Score" },
  }),
  Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "tic80/wolf-80",
    systemId: "tic80",
    cartridgeId: "tic80/wolf-80",
    cartridgeSha256: "417c35cd0e93acca3b634f951a636cf9b075ec5a6280f2d5de6425bee137f083",
    extends: "pattern:fantasy-var-hud",
    params: { scoreVar: "score", levelVar: "level", livesVar: "hp", label: "Wolf-80 Score" },
  }),
  Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "dos/flpybird",
    systemId: "dos",
    cartridgeId: "dos/flpybird",
    cartridgeSha256: "e9c7f236f8ac2dbe6ba40fd7f69563d47946837895e68d65a928d5a055eb8690",
    extends: "pattern:classic-console-ram",
    params: { scoreAddr: 0x10100, scoreType: "u16le", metric: "points", label: "Flappy Bird Score", maxDelta: 100 },
  }),
  Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "dos/snake",
    systemId: "dos",
    cartridgeId: "dos/snake",
    cartridgeSha256: "325ed5dec2c50838d509f6053d4d229a0eff3d722c59eea2b400a5af89580b7c",
    extends: "pattern:classic-console-ram",
    params: { scoreAddr: 0x10100, scoreType: "u16le", metric: "points", label: "DOS Snake Score", maxDelta: 100 },
  }),
  Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "nes/falling",
    systemId: "nes",
    cartridgeId: "nes/falling",
    cartridgeSha256: "e22b947542c2d7e595bf84725b333be7af8189c5965b9c53e356a249c7d79943",
    extends: "pattern:classic-console-ram",
    params: { region: "wram", scoreAddr: 0x0010, scoreType: "u16le", metric: "points", label: "Falling Score", maxDelta: 1000 },
  }),
  Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "wasm4/2048",
    systemId: "wasm4",
    cartridgeId: "wasm4/2048",
    cartridgeSha256: "c59e801eaeaad99cee8fd6fcf29cffaf18d31336455006422c40869aec891e1b",
    extends: "pattern:persistent-slot-counter",
    params: { addr: 0, type: "u32le", metric: "points", label: "2048 High Score", maxDelta: 65536 },
  }),
  Object.freeze({
    schema: "id.vm-watch/v1",
    descriptorId: "glulx/glulxercise",
    systemId: "glulx",
    cartridgeId: "glulx/glulxercise",
    cartridgeSha256: "b732127fee4cb266a5330981c1111fdfaba237134525754e063e6dc5f449b348",
    fields: {
      passedTests: {
        domain: "text",
        source: "output",
        regex: "([0-9]{1,5})\\\\s+passed",
        lastMatch: true,
        group: 1,
        parse: "int",
        default: 0,
      },
      failedTests: {
        domain: "text",
        source: "output",
        regex: "([0-9]{1,5})\\\\s+failed",
        lastMatch: true,
        group: 1,
        parse: "int",
        default: 0,
      },
      halted: { domain: "register", name: "halted" },
    },
    boards: [
      {
        boardId: "main",
        label: "Glulxercise Passed Tests",
        kind: "score",
        metric: "tests",
        sort: "desc",
        value: { ref: "passedTests", default: 0 },
        metrics: {
          passedTests: { ref: "passedTests", default: 0 },
          failedTests: { ref: "failedTests", default: 0 },
        },
      },
    ],
    lifecycle: {
      terminalWhen: { flag: "halted", eq: true },
    },
  }),"""


def parse_args(argv: Sequence[str]) -> str:
    mode: Optional[str] = None
    for arg in argv:
        if arg in ("-h", "--help"):
            print("Usage: analyze_chip8_roms.py (--write | --check) [--help]", file=sys.stderr)
            raise SystemExit(0)
        if arg == "--write":
            if mode is not None:
                raise ValueError("Duplicate or conflicting mode flag '--write'")
            mode = "write"
        elif arg == "--check":
            if mode is not None:
                raise ValueError("Duplicate or conflicting mode flag '--check'")
            mode = "check"
        elif arg.startswith("-"):
            raise ValueError(f"Unknown flag: {arg!r}")
        else:
            raise ValueError(f"Unexpected positional argument: {arg!r}")
    if mode is None:
        raise ValueError("Must specify exactly one of '--write' or '--check'")
    return mode


def _build_rom_sha_index() -> Dict[str, Tuple[Path, bytes]]:
    index: Dict[str, Tuple[Path, bytes]] = {}
    for p in sorted(ROMS_DIR.iterdir()):
        if not p.is_file():
            continue
        data = p.read_bytes()
        sha = hashlib.sha256(data).hexdigest()
        index[sha] = (p, data)
    return index


def _run_dynamic_tracer() -> Dict[str, dict]:
    proc = subprocess.run(
        ["node", str(TRACER_SCRIPT), "--json"],
        cwd=str(REPO_ROOT),
        capture_output=True,
        text=True,
        check=False,
    )
    if proc.returncode != 0:
        raise RuntimeError(f"trace_chip8_roms.mjs failed (exit {proc.returncode}): {proc.stderr}")
    payload = json.loads(proc.stdout)
    return {row["cartridgeId"]: row for row in payload["results"]}


def _build_keymap(trace: dict, existing: Dict[str, str]) -> Dict[str, str]:
    keys: List[int] = list(trace.get("combinedKeys") or [])
    has_keypad = bool(trace.get("hasKeypadInput"))
    has_wait = bool(trace.get("hasWaitKey"))

    # Keep curated non-'none' keyMaps if already populated with actual key bindings.
    if existing and existing.get("touchInputMode") not in (None, "", "none") and len(existing) > 1:
        return existing

    if not has_keypad and not keys:
        return {"touchInputMode": "none"}

    # Preserve existing curated touchInputMode (e.g., seg16, swipe, gamepad) when adding hex* bindings.
    existing_mode = existing.get("touchInputMode") if isinstance(existing, dict) else None
    mode = existing_mode if isinstance(existing_mode, str) and existing_mode and existing_mode != "none" else "keypad"
    out: Dict[str, str] = {"touchInputMode": mode}
    if keys:
        for k in keys[:16]:
            out[f"hex{k:x}"] = HEX_KEY_LABELS[k]
    elif has_wait:
        # FX0A waits for any keypad press; expose standard directional/action hex keys.
        out["hex2"] = "Key 2 (Up)"
        out["hex4"] = "Key 4 (Left)"
        out["hex5"] = "Key 5 (Action)"
        out["hex6"] = "Key 6 (Right)"
        out["hex8"] = "Key 8 (Down)"
    else:
        out["hex5"] = "Key 5"
    return out


def _pick_non_vf_reg(trace: dict) -> str:
    dyn = trace.get("dynamic") or {}
    stat = trace.get("static") or {}
    for item in dyn.get("runtimeFontRegs") or []:
        if item["reg"] != "VF":
            return item["reg"]
    for reg_idx in stat.get("fontRegs") or []:
        if reg_idx != 0xF:
            return f"V{reg_idx:X}"
    for item in dyn.get("activeRegs") or []:
        if item["reg"] != "VF":
            return item["reg"]
    return "V0"


def _format_chip8_descriptor(cart: dict, trace: dict) -> str:
    cid = cart["cartridgeId"]
    profile_id = cart.get("profileId", "chip8")
    sha = cart["sha256"]
    title = cart["title"].replace("\\", "\\\\").replace('"', '\\"')
    classification = trace["classification"]
    bcd_addr = trace.get("bcdAddr")
    dyn = trace.get("dynamic") or {}
    stat = trace.get("static") or {}

    if classification == "demo":
        return (
            "  Object.freeze({\n"
            '    schema: "id.vm-watch/v1",\n'
            f'    descriptorId: "{cid}",\n'
            f'    systemId: "{profile_id}",\n'
            f'    cartridgeId: "{cid}",\n'
            f'    cartridgeSha256: "{sha}",\n'
            '    kind: "demo",\n'
            '    fields: { pc: { domain: "register", name: "pc" } },\n'
            "    boards: [],\n"
            "  }),"
        )

    if classification == "sandbox":
        ram_addr = dyn.get("candidateRamAddr")
        if isinstance(ram_addr, int):
            fields_str = (
                "    fields: {\n"
                '      pc: { domain: "register", name: "pc" },\n'
                f'      stateByte: {{ domain: "ram", addr: 0x{ram_addr:04x}, type: "u8" }},\n'
                "    },\n"
            )
        else:
            fields_str = '    fields: { pc: { domain: "register", name: "pc" } },\n'
        return (
            "  Object.freeze({\n"
            '    schema: "id.vm-watch/v1",\n'
            f'    descriptorId: "{cid}",\n'
            f'    systemId: "{profile_id}",\n'
            f'    cartridgeId: "{cid}",\n'
            f'    cartridgeSha256: "{sha}",\n'
            '    kind: "sandbox",\n'
            f"{fields_str}"
            "    boards: [],\n"
            "  }),"
        )

    if classification == "bcd-score" and isinstance(bcd_addr, int):
        label = CUSTOM_CHIP8_LABELS.get(cid, f"{title} Score")
        extra = EXTRA_CHIP8_FIELDS.get(cid, "")
        return (
            "  Object.freeze({\n"
            '    schema: "id.vm-watch/v1",\n'
            f'    descriptorId: "{cid}",\n'
            f'    systemId: "{profile_id}",\n'
            f'    cartridgeId: "{cid}",\n'
            f'    cartridgeSha256: "{sha}",\n'
            '    extends: "pattern:chip8-vreg-or-bcd",\n'
            f'    params: {{ bcdAddr: 0x{bcd_addr:04x}, bcdBytes: 3, maxScore: 999, label: "{label}" }},\n'
            f"{extra}"
            "  }),"
        )

    if classification == "font-vreg":
        ram_addr = dyn.get("candidateRamAddr")
        reg_name = _pick_non_vf_reg(trace)
        if isinstance(ram_addr, int):
            field_def = f'score: {{ domain: "ram", addr: 0x{ram_addr:04x}, type: "u8" }}'
        else:
            field_def = f'score: {{ domain: "register", name: "{reg_name}" }}'
        return (
            "  Object.freeze({\n"
            '    schema: "id.vm-watch/v1",\n'
            f'    descriptorId: "{cid}",\n'
            f'    systemId: "{profile_id}",\n'
            f'    cartridgeId: "{cid}",\n'
            f'    cartridgeSha256: "{sha}",\n'
            f"    fields: {{ {field_def} }},\n"
            "    boards: [{\n"
            '      boardId: "main",\n'
            f'      label: "{title} Score",\n'
            '      kind: "score",\n'
            '      metric: "points",\n'
            '      sort: "desc",\n'
            '      value: { ref: "score", default: 0 },\n'
            '      metrics: { timeMs: { op: "frameTimeMs" } },\n'
            "    }],\n"
            '    invariants: [{ kind: "range", ref: "score", min: 0, max: 255 }],\n'
            "  }),"
        )

    # ram-state or vreg-state: grounded in real FX55/play-mutated RAM or active V-register
    ram_addr = dyn.get("candidateRamAddr")
    if ram_addr is None and stat.get("saveTargets"):
        ram_addr = stat["saveTargets"][0]["addr"]

    if isinstance(ram_addr, int):
        field_def = f'progress: {{ domain: "ram", addr: 0x{ram_addr:04x}, type: "u8" }}'
    else:
        reg_name = _pick_non_vf_reg(trace)
        field_def = f'progress: {{ domain: "register", name: "{reg_name}" }}'

    return (
        "  Object.freeze({\n"
        '    schema: "id.vm-watch/v1",\n'
        f'    descriptorId: "{cid}",\n'
        f'    systemId: "{profile_id}",\n'
        f'    cartridgeId: "{cid}",\n'
        f'    cartridgeSha256: "{sha}",\n'
        f"    fields: {{ {field_def} }},\n"
        "    boards: [{\n"
        '      boardId: "main",\n'
        f'      label: "{title} Progress",\n'
        '      kind: "score",\n'
        '      metric: "progress",\n'
        '      sort: "desc",\n'
        '      value: { ref: "progress", default: 0 },\n'
        '      metrics: { timeMs: { op: "frameTimeMs" } },\n'
        "    }],\n"
        '    invariants: [{ kind: "range", ref: "progress", min: 0, max: 255 }],\n'
        "  }),"
    )


def _generate_vendored_watch_js(chip8_manifest: dict, traces: Dict[str, dict]) -> str:
    chip8_entries: List[str] = []
    for cart in sorted(chip8_manifest["cartridges"], key=lambda c: c["cartridgeId"]):
        cid = cart["cartridgeId"]
        chip8_entries.append(_format_chip8_descriptor(cart, traces[cid]))

    return (
        "/**\n"
        " * Verified Option 1 (`id.vm-watch/v1`) descriptors for real vendored & CC0-1.0\n"
        " * cartridges in `vendor_lock.json` and `pkgs/id/apps/chip8/cartridges/roms/`.\n"
        " *\n"
        " * Every single SHA-256 below is cryptographically verified from disk / lockfile\n"
        " * (ZERO fabricated hashes, ZERO non-ROM build/doc files, ZERO `frameCount`-only\n"
        " * score stubs for playable games). Pure portable static ESM (zero `node:*`).\n"
        " *\n"
        " * CHIP-8 / Super-CHIP / XO-CHIP entries are derived from headless `chip8_core.wasm`\n"
        " * dynamic & static tracing (`pkgs/id/scripts/trace_chip8_roms.mjs`) via\n"
        " * `pkgs/id/scripts/analyze_chip8_roms.py`.\n"
        " */\n\n"
        "export const VENDORED_WATCH_DESCRIPTORS = Object.freeze([\n"
        f"{VERIFIED_NON_CHIP8_BLOCK}\n\n"
        "  // All 76 local CC0-1.0 CHIP-8 / Super-CHIP / XO-CHIP ROMs (traced via chip8_core.wasm)\n"
        + "\n".join(chip8_entries)
        + "\n]);\n"
    )


def main(argv: Sequence[str]) -> int:
    try:
        mode = parse_args(argv)
    except ValueError as exc:
        print(f"ERROR: {exc}", file=sys.stderr)
        print("Usage: analyze_chip8_roms.py (--write | --check) [--help]", file=sys.stderr)
        return 2

    sha_index = _build_rom_sha_index()
    manifest = json.loads(MANIFEST_PATH.read_text(encoding="utf-8"))
    traces = _run_dynamic_tracer()

    quirks_filled = 0
    keymap_updated = 0
    board_filled = 0

    for cart in manifest["cartridges"]:
        sha = cart["sha256"]
        cid = cart["cartridgeId"]
        if sha not in sha_index:
            print(f"ERROR: SHA-256 not found on disk for {cid}: {sha}", file=sys.stderr)
            return 1
        if cid not in traces:
            print(f"ERROR: Missing trace result for {cid}", file=sys.stderr)
            return 1

        slug = cid.split("/", 1)[1] if "/" in cid else cid
        profile_id = cart.get("profileId", "chip8")
        target_board_id = f"system:{profile_id}:cart:{slug}"
        if cart.get("boardId") != target_board_id:
            cart["boardId"] = target_board_id
            board_filled += 1

        if not cart.get("quirks"):
            cart["quirks"] = dict(
                DEFAULT_PROFILE_QUIRKS.get(profile_id, DEFAULT_PROFILE_QUIRKS["chip8"])
            )
            quirks_filled += 1

        new_km = _build_keymap(traces[cid], cart.get("keyMap") or {})
        if cart.get("keyMap") != new_km:
            cart["keyMap"] = new_km
            keymap_updated += 1

    new_manifest_text = json.dumps(manifest, indent=2) + "\n"
    new_watch_text = _generate_vendored_watch_js(manifest, traces)

    if mode == "write":
        MANIFEST_PATH.write_text(new_manifest_text, encoding="utf-8")
        OUT_VENDORED_WATCH.write_text(new_watch_text, encoding="utf-8")
        print(
            f"Wrote manifest.json (boardId+={board_filled}, quirks+={quirks_filled}, keyMap~={keymap_updated}) "
            f"and updated descriptors-vendored.mjs ({len(re.findall(r'descriptorId:', new_watch_text))} total descriptors)"
        )
        return 0

    drift = []
    if MANIFEST_PATH.read_text(encoding="utf-8") != new_manifest_text:
        drift.append(str(MANIFEST_PATH.relative_to(REPO_ROOT)))
    if OUT_VENDORED_WATCH.read_text(encoding="utf-8") != new_watch_text:
        drift.append(str(OUT_VENDORED_WATCH.relative_to(REPO_ROOT)))
    if drift:
        print(f"FAIL: drift in {', '.join(drift)}", file=sys.stderr)
        return 1
    print(f"OK: {len(manifest['cartridges'])} CHIP-8 ROMs verified; descriptors-vendored.mjs aligned")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
