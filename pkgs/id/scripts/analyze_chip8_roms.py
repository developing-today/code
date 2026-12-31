#!/usr/bin/env python3
"""Analyze all 76 real CHIP-8 / Super-CHIP / XO-CHIP ROMs on disk and update
manifest.json (boardId, quirks, keyMap) + generate verified vendored vm-watch
descriptor entries using exact disk-verified SHA-256 digests.

CLI argument contract (#3352):
  Usage: analyze_chip8_roms.py (--write | --check) [--help]
  - Unknown flags, duplicate flags, conflicting modes, and stray positionals
    exit 2 before reading or modifying any files.
"""

from __future__ import annotations

import hashlib
import json
import re
import sys
from pathlib import Path
from typing import Dict, List, Optional, Sequence, Tuple

REPO_ROOT = Path(__file__).resolve().parents[3]
CHIP8_DIR = REPO_ROOT / "pkgs" / "id" / "apps" / "chip8" / "cartridges"
ROMS_DIR = CHIP8_DIR / "roms"
MANIFEST_PATH = CHIP8_DIR / "manifest.json"
VENDORED_JSON_PATH = REPO_ROOT / "pkgs" / "id-explorer" / "src" / "vendored-cartridges.json"
OUT_VENDORED_WATCH = REPO_ROOT / "pkgs" / "id-explorer" / "platforms" / "ram-watch" / "descriptors-vendored.mjs"

# Preserve existing curated key labels for canonical keypad hex digits
HEX_KEY_LABELS = {
    0x0: "Key 0", 0x1: "Key 1", 0x2: "Key 2", 0x3: "Key 3",
    0x4: "Key 4", 0x5: "Key 5", 0x6: "Key 6", 0x7: "Key 7",
    0x8: "Key 8", 0x9: "Key 9", 0xA: "Key A", 0xB: "Key B",
    0xC: "Key C", 0xD: "Key D", 0xE: "Key E", 0xF: "Key F",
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


def _analyze_rom_bytes(data: bytes) -> Dict[str, object]:
    """Scan CHIP-8 opcodes for keypad usage (EX9E/EXA1/FX0A) and static ANNN+FX33 BCD."""
    last_ld_imm: Dict[int, int] = {}
    last_i: Optional[int] = None
    keys_used: set[int] = set()
    has_wait_key = False
    bcd_targets: List[int] = []

    n = len(data)
    for pc in range(0, n - 1, 2):
        hi = data[pc]
        lo = data[pc + 1]
        op = (hi << 8) | lo
        top = op >> 12
        x = (op >> 8) & 0xF
        nn = op & 0xFF
        nnn = op & 0xFFF

        if top == 0x6:
            last_ld_imm[x] = nn & 0xF
        elif top == 0xA:
            last_i = nnn
        elif top == 0xE and nn in (0x9E, 0xA1):
            if x in last_ld_imm:
                keys_used.add(last_ld_imm[x])
        elif top == 0xF and nn == 0x0A:
            has_wait_key = True
        elif top == 0xF and nn == 0x33:
            if last_i is not None and 0x200 <= last_i <= 0xFFA:
                bcd_targets.append(last_i)

    return {
        "keys": sorted(keys_used),
        "hasWaitKey": has_wait_key,
        "bcdAddr": bcd_targets[0] if bcd_targets else None,
    }


def _build_keymap(analysis: Dict[str, object], existing: Dict[str, str]) -> Dict[str, str]:
    if existing:
        return existing
    keys: List[int] = analysis["keys"]  # type: ignore[assignment]
    if not keys:
        return {"touchInputMode": "none"}
    out: Dict[str, str] = {"touchInputMode": "keypad"}
    # Common WASD/directional heuristic for display hints only (string->string).
    for k in keys[:8]:
        out[f"hex{k:x}"] = HEX_KEY_LABELS[k]
    return out


def _generate_vendored_watch_js(
    existing_descriptors_text: str,
    chip8_manifest: dict,
    chip8_analyses: Dict[str, Dict[str, object]],
    vendored_catalog: dict,
) -> str:
    # Keep all existing hand-curated entries intact (parse existing descriptorIds).
    existing_ids = set(re.findall(r'descriptorId:\s*"([^"]+)"', existing_descriptors_text))
    existing_systems = set(re.findall(r'systemId:\s*"([^"]+)"', existing_descriptors_text))
    existing_shas = set(re.findall(r'cartridgeSha256:\s*"([0-9a-f]{64})"', existing_descriptors_text))

    additions: List[str] = []

    # 1. Add verified descriptors for all remaining CHIP-8 / Super-CHIP / XO-CHIP carts.
    for cart in sorted(chip8_manifest["cartridges"], key=lambda c: c["cartridgeId"]):
        cid = cart["cartridgeId"]
        profile_id = cart.get("profileId", "chip8")
        slug = cid.split("/", 1)[1] if "/" in cid else cid
        desc_id = f"{profile_id}/{slug}"
        sha = cart["sha256"]
        if desc_id in existing_ids or cid in existing_ids or sha in existing_shas:
            continue
        title = cart["title"].replace("\\", "\\\\").replace('"', '\\"')
        analysis = chip8_analyses.get(sha, {})
        bcd_addr = analysis.get("bcdAddr")
        if isinstance(bcd_addr, int) and 0x200 <= bcd_addr <= 0xFFA:
            additions.append(
                "  Object.freeze({\n"
                '    schema: "id.vm-watch/v1",\n'
                f'    descriptorId: "{desc_id}",\n'
                f'    systemId: "{profile_id}",\n'
                f'    cartridgeId: "{cid}",\n'
                f'    cartridgeSha256: "{sha}",\n'
                '    extends: "pattern:chip8-vreg-or-bcd",\n'
                f'    params: {{ bcdAddr: 0x{bcd_addr:04x}, bcdBytes: 3, maxScore: 999, label: "{title} Score" }},\n'
                "  }),"
            )
        else:
            additions.append(
                "  Object.freeze({\n"
                '    schema: "id.vm-watch/v1",\n'
                f'    descriptorId: "{desc_id}",\n'
                f'    systemId: "{profile_id}",\n'
                f'    cartridgeId: "{cid}",\n'
                f'    cartridgeSha256: "{sha}",\n'
                '    fields: { frameCount: { domain: "register", name: "frameCount" } },\n'
                "    boards: [{\n"
                f'      boardId: "main",\n'
                f'      label: "{title} Frames",\n'
                '      kind: "score",\n'
                '      metric: "frames",\n'
                '      sort: "desc",\n'
                '      value: { ref: "frameCount", default: 0 },\n'
                "    }],\n"
                "  }),"
            )
        existing_ids.add(desc_id)
        existing_systems.add(profile_id)
        existing_shas.add(sha)

    # 2. Add one verified vendored cartridge descriptor per remaining VM system
    #    from vendored-cartridges.json (using real lockfile SHA-256 digests).
    by_sys: Dict[str, dict] = {}
    for entry in vendored_catalog.get("cartridges", []):
        sid = entry.get("systemId")
        if sid and sid not in by_sys and isinstance(entry.get("sha256"), str) and len(entry["sha256"]) == 64:
            by_sys[sid] = entry

    target_systems = (
        "gb", "gbc", "gba", "genesis", "liko12", "lowres-nx",
        "makecode-arcade", "microw8", "n64", "psx", "snes", "uxn", "vircon32",
    )
    for sid in target_systems:
        if sid in existing_systems:
            continue
        entry = by_sys.get(sid)
        if not entry:
            continue
        cid = entry["cartridgeId"]
        sha = entry["sha256"]
        title = str(entry.get("title") or cid).replace("\\", "\\\\").replace('"', '\\"')
        if sid == "makecode-arcade":
            additions.append(
                "  Object.freeze({\n"
                '    schema: "id.vm-watch/v1",\n'
                f'    descriptorId: "{cid}",\n'
                f'    systemId: "{sid}",\n'
                f'    cartridgeId: "{cid}",\n'
                f'    cartridgeSha256: "{sha}",\n'
                '    extends: "pattern:makecode-info-score",\n'
                "  }),"
            )
        elif sid in ("liko12", "lowres-nx"):
            additions.append(
                "  Object.freeze({\n"
                '    schema: "id.vm-watch/v1",\n'
                f'    descriptorId: "{cid}",\n'
                f'    systemId: "{sid}",\n'
                f'    cartridgeId: "{cid}",\n'
                f'    cartridgeSha256: "{sha}",\n'
                '    extends: "pattern:fantasy-var-hud",\n'
                f'    params: {{ scoreVar: "score", levelVar: "level", livesVar: "lives", label: "{title} Score" }},\n'
                "  }),"
            )
        elif sid in ("gb", "gbc", "gba", "snes", "genesis", "n64", "psx", "vircon32"):
            additions.append(
                "  Object.freeze({\n"
                '    schema: "id.vm-watch/v1",\n'
                f'    descriptorId: "{cid}",\n'
                f'    systemId: "{sid}",\n'
                f'    cartridgeId: "{cid}",\n'
                f'    cartridgeSha256: "{sha}",\n'
                '    extends: "pattern:persistent-slot-counter",\n'
                f'    params: {{ addr: 0, type: "u32le", metric: "points", label: "{title} Score", maxDelta: 10000 }},\n'
                "  }),"
            )
        else:
            # microw8, uxn: clean frame-progress / register watch descriptor
            additions.append(
                "  Object.freeze({\n"
                '    schema: "id.vm-watch/v1",\n'
                f'    descriptorId: "{cid}",\n'
                f'    systemId: "{sid}",\n'
                f'    cartridgeId: "{cid}",\n'
                f'    cartridgeSha256: "{sha}",\n'
                '    fields: { frameCount: { domain: "register", name: "frameCount" } },\n'
                "    boards: [{\n"
                '      boardId: "main",\n'
                f'      label: "{title} Frames",\n'
                '      kind: "score",\n'
                '      metric: "frames",\n'
                '      sort: "desc",\n'
                '      value: { ref: "frameCount", default: 0 },\n'
                "    }],\n"
                "  }),"
            )
        existing_systems.add(sid)

    if not additions:
        return existing_descriptors_text

    marker = "]);"
    idx = existing_descriptors_text.rfind(marker)
    if idx == -1:
        raise ValueError("Could not find closing ]); in descriptors-vendored.mjs")
    block = "\n  // Auto-generated verified ROM & lockfile descriptors (analyze_chip8_roms.py)\n" + "\n".join(additions) + "\n"
    return existing_descriptors_text[:idx] + block + existing_descriptors_text[idx:]


def main(argv: Sequence[str]) -> int:
    try:
        mode = parse_args(argv)
    except ValueError as exc:
        print(f"ERROR: {exc}", file=sys.stderr)
        print("Usage: analyze_chip8_roms.py (--write | --check) [--help]", file=sys.stderr)
        return 2

    sha_index = _build_rom_sha_index()
    manifest = json.loads(MANIFEST_PATH.read_text(encoding="utf-8"))
    vendored_catalog = json.loads(VENDORED_JSON_PATH.read_text(encoding="utf-8"))
    analyses: Dict[str, Dict[str, object]] = {}

    quirks_filled = 0
    keymap_filled = 0
    board_filled = 0

    for cart in manifest["cartridges"]:
        sha = cart["sha256"]
        if sha not in sha_index:
            print(f"ERROR: SHA-256 not found on disk for {cart['cartridgeId']}: {sha}", file=sys.stderr)
            return 1
        _, data = sha_index[sha]
        analysis = _analyze_rom_bytes(data)
        analyses[sha] = analysis

        cid = cart["cartridgeId"]
        slug = cid.split("/", 1)[1] if "/" in cid else cid
        profile_id = cart.get("profileId", "chip8")
        target_board_id = f"system:{profile_id}:cart:{slug}"
        if cart.get("boardId") != target_board_id:
            cart["boardId"] = target_board_id
            board_filled += 1

        if not cart.get("quirks"):
            cart["quirks"] = dict(DEFAULT_PROFILE_QUIRKS.get(profile_id, DEFAULT_PROFILE_QUIRKS["chip8"]))
            quirks_filled += 1

        if not cart.get("keyMap"):
            cart["keyMap"] = _build_keymap(analysis, cart.get("keyMap") or {})
            keymap_filled += 1

    new_manifest_text = json.dumps(manifest, indent=2) + "\n"
    existing_watch_text = OUT_VENDORED_WATCH.read_text(encoding="utf-8")
    new_watch_text = _generate_vendored_watch_js(existing_watch_text, manifest, analyses, vendored_catalog)

    if mode == "write":
        MANIFEST_PATH.write_text(new_manifest_text, encoding="utf-8")
        OUT_VENDORED_WATCH.write_text(new_watch_text, encoding="utf-8")
        print(
            f"Wrote manifest.json (boardId+={board_filled}, quirks+={quirks_filled}, keyMap+={keymap_filled}) "
            f"and updated descriptors-vendored.mjs ({len(re.findall(r'descriptorId:', new_watch_text))} total descriptors)"
        )
        return 0

    drift = []
    if MANIFEST_PATH.read_text(encoding="utf-8") != new_manifest_text:
        drift.append(str(MANIFEST_PATH.relative_to(REPO_ROOT)))
    if existing_watch_text != new_watch_text:
        drift.append(str(OUT_VENDORED_WATCH.relative_to(REPO_ROOT)))
    if drift:
        print(f"FAIL: drift in {', '.join(drift)}", file=sys.stderr)
        return 1
    print(f"OK: {len(manifest['cartridges'])} CHIP-8 ROMs verified; descriptors-vendored.mjs aligned")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
