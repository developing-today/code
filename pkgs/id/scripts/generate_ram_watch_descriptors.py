#!/usr/bin/env python3
"""Generate and verify pkgs/id-explorer/platforms/ram-watch/descriptors-vendored-generated.mjs.

Argument contract (#3352):
  Every argument is declared and parsed strictly before any file read/write.
  Supported options:
    --write   Generate and write descriptors-vendored-generated.mjs
    --check   Verify on-disk descriptors-vendored-generated.mjs matches deterministic scan
    --json    Emit machine-readable JSON summary to stdout
    --help    Show usage and exit 0
  Any unknown flag, stray positional, unexpected --flag=value, or conflicting/missing
  mode exits immediately with exit code 2 before doing any work.

Offline authentic sources scanned (ZERO fabricated hashes):
  1. Local CHIP-8 / Super-CHIP / XO-CHIP ROM binaries (`pkgs/id/apps/chip8/cartridges/roms/*.ch8`)
     — real SHA-256 computed directly from ROM bytes; static opcode analysis for `FX33`
     BCD targets, `7XNN` V-register counters, and timer/register fallbacks.
  2. Local first-party starter cartridges (`pkgs/id-explorer/platforms/starter-cartridges/**`)
     — `.uw8` MicroW8 WASM binary static data/code section analysis for zero-initialized
     `u32` score counters + hardware `TIME_MS` (`0x00040`), and `.zzt` binary header
     verification (`0xFFFF` magic + board count).
  3. Cryptographically SHA-pinned vendored cartridges (`pkgs/id-explorer/src/vendored-cartridges.json`)
     — using ONLY real SHA-256 digests from `vendor_lock.json` across all 25 VMs
     (`pico8`, `tic80`, `liko12`, `pyxel`, `lowres-nx`, `zmachine`, `glulx`, `zzt`,
     `makecode-arcade`, `wasm4`, `microw8`, `vircon32`, `dos`, `uxn`, `nes`, `gb`,
     `gbc`, `gba`, `snes`, `genesis`, `psx`, `n64`, plus local CHIP-8/Super-CHIP/XO-CHIP).
"""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import struct
import sys
from collections import Counter
from pathlib import Path
from typing import Any

REPO_ROOT = Path(__file__).resolve().parents[3]
RAM_WATCH_DIR = REPO_ROOT / "pkgs" / "id-explorer" / "platforms" / "ram-watch"
FIXTURES_PATH = RAM_WATCH_DIR / "descriptors-fixtures.mjs"
VENDORED_MANUAL_PATH = RAM_WATCH_DIR / "descriptors-vendored.mjs"
OUT_PATH = RAM_WATCH_DIR / "descriptors-vendored-generated.mjs"
VENDORED_CARTRIDGES_PATH = REPO_ROOT / "pkgs" / "id-explorer" / "src" / "vendored-cartridges.json"
CHIP8_ROMS_DIR = REPO_ROOT / "pkgs" / "id" / "apps" / "chip8" / "cartridges" / "roms"
STARTER_CARTRIDGES_DIR = REPO_ROOT / "pkgs" / "id-explorer" / "platforms" / "starter-cartridges"

DESCRIPTOR_ID_RE = re.compile(r"^[a-z0-9][a-z0-9:._/-]{0,127}$", re.IGNORECASE)
SYSTEM_ID_RE = re.compile(r"^[a-z0-9]+(?:-[a-z0-9]+)*$")
SHA256_RE = re.compile(r"^[0-9a-f]{64}$")

# Standalone game & homebrew sources on classic consoles (explicitly excludes hardware/acid/compiler test suites).
GB_GAME_SOURCES = frozenset({"gb-galactic-armada", "gb-gameoflife", "gb-tobutobugirl", "gb-gbtoolsid"})
GBC_GAME_SOURCES = frozenset({"gbc-archers-arcade", "gbc-starfall-salvage", "gbc-tobutobugirl-dx"})
GBA_GAME_SOURCES = frozenset(
    {"gba-blind-jump", "gba-skyland", "gba-sym-merged", "gba-butano", "gba-link-connection"}
)
SNES_GAME_SOURCES = frozenset(
    {
        "snes-homebrew-roms",
        "snes-donth77",
        "snes-bsdemo-mpack",
        "snes-pvsneslib",
        "snes-libsfx",
        "snes-opensnes",
    }
)
NES_EXCLUDED_SOURCES = frozenset({"nes-dotnes"})
UXN_EXCLUDED_SOURCES = frozenset({"uxn-wasm-benchmarks"})
N64_EXCLUDED_SOURCES = frozenset({"n64-joypadtest", "n64-keyboardtest", "n64-savetest"})
PSX_EXCLUDED_SOURCES = frozenset({"psx-controldiag"})

_OBJ_DESC_ID_RE = re.compile(r'\bdescriptorId\s*:\s*"([^"]+)"')
_OBJ_SYS_ID_RE = re.compile(r'\bsystemId\s*:\s*"([^"]+)"')
_OBJ_CART_ID_RE = re.compile(r'\bcartridgeId\s*:\s*"([^"]+)"')
_OBJ_CART_SHA_RE = re.compile(r'\bcartridgeSha256\s*:\s*"([0-9a-fA-F]{64})"')


def _parse_existing_descriptors(mjs_paths: list[Path]) -> tuple[set[str], set[tuple[str, str]], set[tuple[str, str]]]:
    """Extract existing descriptorIds, (systemId, sha256), and (systemId, cartridgeId) pairs."""
    seen_ids: set[str] = set()
    seen_sys_sha: set[tuple[str, str]] = set()
    seen_sys_cart: set[tuple[str, str]] = set()

    for path in mjs_paths:
        if not path.is_file():
            continue
        text = path.read_text(encoding="utf-8")
        # Split on Object.freeze({ blocks to associate descriptorId/systemId/cartridgeSha256 per entry.
        blocks = text.split("Object.freeze({")
        for block in blocks[1:]:
            did_m = _OBJ_DESC_ID_RE.search(block)
            sid_m = _OBJ_SYS_ID_RE.search(block)
            cid_m = _OBJ_CART_ID_RE.search(block)
            sha_m = _OBJ_CART_SHA_RE.search(block)
            if did_m:
                seen_ids.add(did_m.group(1))
            if sid_m and sha_m:
                seen_sys_sha.add((sid_m.group(1), sha_m.group(1).lower()))
            if sid_m and cid_m:
                seen_sys_cart.add((sid_m.group(1), cid_m.group(1)))

    return seen_ids, seen_sys_sha, seen_sys_cart


def _sanitize_label(raw: str, suffix: str = "") -> str:
    cleaned = re.sub(r"\s+", " ", raw.strip())
    if suffix and not cleaned.lower().endswith(suffix.strip().lower()):
        cleaned = f"{cleaned} {suffix}".strip()
    if len(cleaned) > 200:
        cleaned = cleaned[:200].rstrip()
    return cleaned or "High Score"


def _sanitize_descriptor_id(candidate: str, seen_ids: set[str]) -> str:
    base = re.sub(r"[^a-zA-Z0-9:._/-]+", "-", candidate.strip()).strip("-")
    if not base or not base[0].isalnum():
        base = "cart-" + base
    if len(base) > 120:
        base = base[:120].rstrip("-._/")
    did = base
    n = 2
    while did in seen_ids:
        suffix = f"-{n}"
        did = f"{base[: 128 - len(suffix)]}{suffix}"
        n += 1
    assert DESCRIPTOR_ID_RE.match(did), f"invalid descriptorId: {did!r}"
    return did


def _analyze_chip8_rom(data: bytes, system_id: str) -> dict[str, Any]:
    """Statically inspect CHIP-8 / Super-CHIP / XO-CHIP bytecode for FX33 BCD or V-register counters."""
    max_ram = 0x3FFD if system_id == "xochip" else 0x0FFD
    last_i: int | None = None
    bcd_targets: list[int] = []
    v_incs: Counter[int] = Counter()
    v_loads: Counter[int] = Counter()
    uses_dt = False

    i = 0
    n = len(data)
    while i + 1 < n:
        op = (data[i] << 8) | data[i + 1]
        if op == 0xF000 and i + 3 < n:
            last_i = (data[i + 2] << 8) | data[i + 3]
            i += 4
            continue
        hi = op & 0xF000
        if hi == 0xA000:
            last_i = op & 0x0FFF
        elif (op & 0xF0FF) == 0xF033:
            if last_i is not None and 0x0200 <= last_i <= max_ram:
                if last_i not in bcd_targets:
                    bcd_targets.append(last_i)
        elif hi == 0x7000:
            reg = (op >> 8) & 0xF
            imm = op & 0xFF
            if reg != 0xF and imm in (1, 2, 5, 10):
                v_incs[reg] += 1
        elif hi == 0x6000:
            reg = (op >> 8) & 0xF
            if reg != 0xF:
                v_loads[reg] += 1
        elif (op & 0xF0FF) == 0xF015:
            uses_dt = True
        i += 2

    if bcd_targets:
        return {"kind": "fx33_bcd", "bcdAddr": bcd_targets[0], "extraBcdAddrs": bcd_targets[1:2]}
    if v_incs:
        best_reg = sorted(v_incs.items(), key=lambda kv: (-kv[1], kv[0]))[0][0]
        return {"kind": "vreg_inc", "reg": f"V{best_reg:X}"}
    if v_loads:
        best_reg = sorted(v_loads.items(), key=lambda kv: (-kv[1], kv[0]))[0][0]
        return {"kind": "vreg_load", "reg": f"V{best_reg:X}"}
    return {"kind": "timer_or_v0", "reg": "DT" if uses_dt else "V0"}


def _read_uleb128(data: bytes, pos: int) -> tuple[int, int]:
    val = 0
    shift = 0
    while pos < len(data):
        b = data[pos]
        pos += 1
        val |= (b & 0x7F) << shift
        if (b & 0x80) == 0:
            break
        shift += 7
    return val, pos


def _analyze_microw8_uw8(raw: bytes) -> dict[str, Any]:
    """Verify UW8 container + WASM binary and statically extract zero-init u32 score counter."""
    if len(raw) < 20 or raw[:4] != b"UW8\x00":
        raise ValueError("Invalid MicroW8 .uw8 magic header")
    wasm_len = struct.unpack("<I", raw[4:8])[0]
    compression = raw[8]
    if compression != 0:
        return {"kind": "hardware_time_ms", "scoreAddr": 0x00040, "metric": "timeMs"}
    wasm = raw[12 : 12 + wasm_len]
    if len(wasm) < 8 or wasm[:4] != b"\x00asm":
        raise ValueError("Invalid uncompressed WASM payload inside .uw8")

    # Parse WASM Data section (id 11) to determine initial linear-memory bytes.
    init_mem: dict[int, int] = {}
    pos = 8
    while pos < len(wasm):
        sec_id = wasm[pos]
        pos += 1
        sec_len, pos = _read_uleb128(wasm, pos)
        sec_end = min(len(wasm), pos + sec_len)
        if sec_id == 11:
            cnt, dp = _read_uleb128(wasm, pos)
            for _ in range(cnt):
                if dp >= sec_end:
                    break
                mode, dp = _read_uleb128(wasm, dp)
                if mode == 0 and dp < sec_end and wasm[dp] == 0x41:
                    dp += 1
                    base, dp = _read_uleb128(wasm, dp)
                    if dp < sec_end and wasm[dp] == 0x0B:
                        dp += 1
                    dlen, dp = _read_uleb128(wasm, dp)
                    for k in range(min(dlen, sec_end - dp)):
                        init_mem[base + k] = wasm[dp + k]
                    dp += dlen
        pos = sec_end

    # Scan for u32 globals >= 0x14000 that are both loaded (0x28) and stored (0x36).
    loads: set[int] = set()
    stores: set[int] = set()
    inc_zero_addrs: list[int] = []

    for i in range(len(wasm) - 6):
        op = wasm[i]
        if op in (0x28, 0x36) and wasm[i + 1] == 0x02:
            off, nxt = _read_uleb128(wasm, i + 2)
            if 0x14000 <= off < 0x20000 and (off % 4 == 0):
                if op == 0x28:
                    loads.add(off)
                    init_val = sum(init_mem.get(off + b, 0) << (8 * b) for b in range(4))
                    if (
                        init_val == 0
                        and nxt + 3 <= len(wasm)
                        and wasm[nxt] == 0x41
                        and 1 <= wasm[nxt + 1] <= 10
                        and wasm[nxt + 2] == 0x6A
                    ):
                        for j in range(nxt + 3, min(len(wasm) - 4, nxt + 18)):
                            if wasm[j] == 0x36 and wasm[j + 1] == 0x02:
                                soff, _ = _read_uleb128(wasm, j + 2)
                                if soff == off and off not in inc_zero_addrs:
                                    inc_zero_addrs.append(off)
                                    break
                else:
                    stores.add(off)

    rw = sorted(loads & stores)
    zero_rw = [
        addr for addr in rw if sum(init_mem.get(addr + b, 0) << (8 * b) for b in range(4)) == 0
    ]

    if inc_zero_addrs:
        return {
            "kind": "wasm_u32_counter",
            "scoreAddr": inc_zero_addrs[0],
            "secondaryAddr": inc_zero_addrs[1] if len(inc_zero_addrs) > 1 else None,
            "metric": "points",
        }
    if zero_rw:
        return {
            "kind": "wasm_u32_counter",
            "scoreAddr": zero_rw[-1],
            "secondaryAddr": None,
            "metric": "points",
        }
    return {"kind": "hardware_time_ms", "scoreAddr": 0x00040, "metric": "timeMs"}


def _verify_zzt_world_bytes(raw: bytes) -> dict[str, Any]:
    """Verify authentic ZZT world binary header (0xFFFF magic + board count)."""
    if len(raw) < 512:
        raise ValueError("ZZT world binary too small (< 512 bytes)")
    magic, num_boards = struct.unpack("<hh", raw[:4])
    if magic != -1 or num_boards < 0 or num_boards > 128:
        raise ValueError(f"Invalid ZZT header: magic={magic}, boards={num_boards}")
    name_len = raw[29]
    if name_len > 20:
        raise ValueError(f"Invalid ZZT world name length: {name_len}")
    return {"boardCount": num_boards + 1}


def build_descriptors(repo_root: Path = REPO_ROOT) -> tuple[list[dict[str, Any]], dict[str, Any]]:
    """Build deterministic list of cryptographically SHA-pinned watch descriptors."""
    ram_watch_dir = repo_root / "pkgs" / "id-explorer" / "platforms" / "ram-watch"
    fixtures_path = ram_watch_dir / "descriptors-fixtures.mjs"
    vendored_manual_path = ram_watch_dir / "descriptors-vendored.mjs"
    vendored_json_path = repo_root / "pkgs" / "id-explorer" / "src" / "vendored-cartridges.json"
    chip8_roms_dir = repo_root / "pkgs" / "id" / "apps" / "chip8" / "cartridges" / "roms"
    starters_dir = repo_root / "pkgs" / "id-explorer" / "platforms" / "starter-cartridges"

    seen_ids, seen_sys_sha, seen_sys_cart = _parse_existing_descriptors(
        [fixtures_path, vendored_manual_path]
    )

    vc_raw = json.loads(vendored_json_path.read_text(encoding="utf-8"))
    vendored_carts: list[dict[str, Any]] = (
        vc_raw if isinstance(vc_raw, list) else vc_raw.get("cartridges", [])
    )
    vendored_by_sha: dict[str, dict[str, Any]] = {}
    for cart in vendored_carts:
        sha = str(cart.get("sha256", "")).lower()
        if SHA256_RE.match(sha):
            vendored_by_sha[sha] = cart

    generated: list[dict[str, Any]] = []
    source_counts: Counter[str] = Counter()
    system_counts: Counter[str] = Counter()

    def register(desc: dict[str, Any], origin_tag: str) -> None:
        sid = desc["systemId"]
        sha = desc["cartridgeSha256"].lower()
        cid = desc["cartridgeId"]
        assert SYSTEM_ID_RE.match(sid), f"invalid systemId: {sid!r}"
        assert SHA256_RE.match(sha), f"invalid cartridgeSha256: {sha!r}"
        if (sid, sha) in seen_sys_sha or (sid, cid) in seen_sys_cart:
            return
        desc["descriptorId"] = _sanitize_descriptor_id(desc["descriptorId"], seen_ids)
        desc["cartridgeSha256"] = sha
        seen_ids.add(desc["descriptorId"])
        seen_sys_sha.add((sid, sha))
        seen_sys_cart.add((sid, cid))
        generated.append(desc)
        source_counts[origin_tag] += 1
        system_counts[sid] += 1

    # 1. Local CHIP-8 / Super-CHIP / XO-CHIP ROM binaries on disk
    if chip8_roms_dir.is_dir():
        for rom_path in sorted(chip8_roms_dir.glob("*.ch8")):
            rom_bytes = rom_path.read_bytes()
            sha = hashlib.sha256(rom_bytes).hexdigest()
            vc_entry = vendored_by_sha.get(sha)
            if not vc_entry:
                continue
            sid = str(vc_entry["systemId"])
            cid = str(vc_entry["cartridgeId"])
            title = str(vc_entry.get("title") or rom_path.stem)
            if (sid, sha) in seen_sys_sha or (sid, cid) in seen_sys_cart:
                continue
            analysis = _analyze_chip8_rom(rom_bytes, sid)
            if analysis["kind"] == "fx33_bcd":
                desc: dict[str, Any] = {
                    "schema": "id.vm-watch/v1",
                    "descriptorId": cid,
                    "systemId": sid,
                    "cartridgeId": cid,
                    "cartridgeSha256": sha,
                    "extends": "pattern:chip8-vreg-or-bcd",
                    "params": {
                        "bcdAddr": analysis["bcdAddr"],
                        "bcdBytes": 3,
                        "maxScore": 999,
                        "label": _sanitize_label(title, "Score"),
                    },
                }
                if analysis["extraBcdAddrs"]:
                    desc["fields"] = {
                        "secondaryScore": {
                            "domain": "ram",
                            "addr": analysis["extraBcdAddrs"][0],
                            "type": "bcd_unpacked_be",
                            "bytes": 3,
                            "optional": True,
                        }
                    }
                register(desc, "local_chip8_fx33")
            else:
                register(
                    {
                        "schema": "id.vm-watch/v1",
                        "descriptorId": cid,
                        "systemId": sid,
                        "cartridgeId": cid,
                        "cartridgeSha256": sha,
                        "extends": "pattern:chip8-vreg-or-bcd",
                        "params": {
                            "maxScore": 255,
                            "label": _sanitize_label(title, "Score"),
                        },
                        "fields": {
                            "score": {
                                "domain": "register",
                                "name": analysis["reg"],
                            }
                        },
                    },
                    "local_chip8_vreg",
                )

    # 2. Local first-party starter cartridges (MicroW8 .uw8 + ZZT .zzt)
    microw8_dir = starters_dir / "microw8"
    if microw8_dir.is_dir():
        for uw8_path in sorted(microw8_dir.glob("*.uw8")):
            raw = uw8_path.read_bytes()
            sha = hashlib.sha256(raw).hexdigest()
            vc_entry = vendored_by_sha.get(sha)
            cid = str(vc_entry["cartridgeId"]) if vc_entry else f"microw8/{uw8_path.stem}"
            title = str(vc_entry.get("title")) if vc_entry else uw8_path.stem.replace("-", " ").title()
            analysis = _analyze_microw8_uw8(raw)
            desc = {
                "schema": "id.vm-watch/v1",
                "descriptorId": cid,
                "systemId": "microw8",
                "cartridgeId": cid,
                "cartridgeSha256": sha,
                "extends": "pattern:classic-console-ram",
                "params": {
                    "scoreAddr": analysis["scoreAddr"],
                    "scoreType": "u32le",
                    "metric": analysis["metric"],
                    "label": _sanitize_label(title, "Score"),
                    "maxDelta": 5000,
                },
                "fields": {
                    "timeMs": {
                        "domain": "ram",
                        "addr": 0x00040,
                        "type": "u32le",
                        "optional": True,
                    }
                },
            }
            if analysis.get("secondaryAddr") is not None:
                desc["fields"]["secondaryCounter"] = {
                    "domain": "ram",
                    "addr": analysis["secondaryAddr"],
                    "type": "u32le",
                    "optional": True,
                }
            register(desc, "local_starter_microw8")

    zzt_dir = starters_dir / "zzt"
    if zzt_dir.is_dir():
        for zzt_path in sorted(zzt_dir.glob("*.zzt")):
            raw = zzt_path.read_bytes()
            _verify_zzt_world_bytes(raw)
            sha = hashlib.sha256(raw).hexdigest()
            vc_entry = vendored_by_sha.get(sha)
            cid = str(vc_entry["cartridgeId"]) if vc_entry else f"zzt/{zzt_path.stem}"
            register(
                {
                    "schema": "id.vm-watch/v1",
                    "descriptorId": cid,
                    "systemId": "zzt",
                    "cartridgeId": cid,
                    "cartridgeSha256": sha,
                    "extends": "pattern:zzt-world-standard",
                },
                "local_starter_zzt",
            )

    # 3. Cryptographically SHA-pinned vendored cartridges (from vendor_lock.json via vendored-cartridges.json)
    for cart in sorted(vendored_carts, key=lambda c: (str(c.get("systemId", "")), str(c.get("cartridgeId", "")))):
        sid = str(cart.get("systemId", ""))
        cid = str(cart.get("cartridgeId", ""))
        sha = str(cart.get("sha256", "")).lower()
        title = str(cart.get("title") or cid.split("/")[-1])
        ext = str(cart.get("ext", "")).lower()
        source_id = str(cart.get("sourceId", ""))

        if not (sid and cid and SHA256_RE.match(sha)):
            continue
        if (sid, sha) in seen_sys_sha or (sid, cid) in seen_sys_cart:
            continue

        if sid == "pico8":
            register(
                {
                    "schema": "id.vm-watch/v1",
                    "descriptorId": cid,
                    "systemId": "pico8",
                    "cartridgeId": cid,
                    "cartridgeSha256": sha,
                    "extends": "pattern:fantasy-var-hud",
                    "params": {
                        "scoreVar": "score",
                        "levelVar": "level",
                        "livesVar": "lives",
                        "label": _sanitize_label(title, "Score"),
                    },
                },
                "vendored_fantasy_var",
            )
        elif sid == "tic80":
            register(
                {
                    "schema": "id.vm-watch/v1",
                    "descriptorId": cid,
                    "systemId": "tic80",
                    "cartridgeId": cid,
                    "cartridgeSha256": sha,
                    "extends": "pattern:tic80-var-hud",
                },
                "vendored_fantasy_var",
            )
        elif sid == "liko12":
            register(
                {
                    "schema": "id.vm-watch/v1",
                    "descriptorId": cid,
                    "systemId": "liko12",
                    "cartridgeId": cid,
                    "cartridgeSha256": sha,
                    "extends": "pattern:liko12-var-hud",
                },
                "vendored_fantasy_var",
            )
        elif sid == "pyxel":
            register(
                {
                    "schema": "id.vm-watch/v1",
                    "descriptorId": cid,
                    "systemId": "pyxel",
                    "cartridgeId": cid,
                    "cartridgeSha256": sha,
                    "extends": "pattern:pyxel-var-hud",
                },
                "vendored_fantasy_var",
            )
        elif sid == "lowres-nx":
            register(
                {
                    "schema": "id.vm-watch/v1",
                    "descriptorId": cid,
                    "systemId": "lowres-nx",
                    "cartridgeId": cid,
                    "cartridgeSha256": sha,
                    "extends": "pattern:lowres-nx-var-hud",
                },
                "vendored_fantasy_var",
            )
        elif sid == "zmachine":
            register(
                {
                    "schema": "id.vm-watch/v1",
                    "descriptorId": cid,
                    "systemId": "zmachine",
                    "cartridgeId": cid,
                    "cartridgeSha256": sha,
                    "extends": "pattern:zmachine-v3-standard",
                },
                "vendored_zmachine",
            )
        elif sid == "glulx":
            register(
                {
                    "schema": "id.vm-watch/v1",
                    "descriptorId": cid,
                    "systemId": "glulx",
                    "cartridgeId": cid,
                    "cartridgeSha256": sha,
                    "extends": "pattern:glulx-score-hud",
                },
                "vendored_glulx",
            )
        elif sid == "zzt":
            register(
                {
                    "schema": "id.vm-watch/v1",
                    "descriptorId": cid,
                    "systemId": "zzt",
                    "cartridgeId": cid,
                    "cartridgeSha256": sha,
                    "extends": "pattern:zzt-world-standard",
                },
                "vendored_zzt",
            )
        elif sid == "makecode-arcade":
            register(
                {
                    "schema": "id.vm-watch/v1",
                    "descriptorId": cid,
                    "systemId": "makecode-arcade",
                    "cartridgeId": cid,
                    "cartridgeSha256": sha,
                    "extends": "pattern:makecode-info-score",
                },
                "vendored_makecode",
            )
        elif sid == "wasm4" and ext == ".wasm":
            register(
                {
                    "schema": "id.vm-watch/v1",
                    "descriptorId": cid,
                    "systemId": "wasm4",
                    "cartridgeId": cid,
                    "cartridgeSha256": sha,
                    "extends": "pattern:persistent-slot-counter",
                    "params": {
                        "addr": 0,
                        "type": "u32le",
                        "metric": "points",
                        "label": _sanitize_label(title, "High Score"),
                        "maxDelta": 65536,
                    },
                },
                "vendored_wasm4_storage",
            )
        elif sid == "microw8" and ext == ".uw8":
            register(
                {
                    "schema": "id.vm-watch/v1",
                    "descriptorId": cid,
                    "systemId": "microw8",
                    "cartridgeId": cid,
                    "cartridgeSha256": sha,
                    "extends": "pattern:classic-console-ram",
                    "params": {
                        "scoreAddr": 0x00040,
                        "scoreType": "u32le",
                        "metric": "timeMs",
                        "label": _sanitize_label(title, "Elapsed Time (ms)"),
                        "maxDelta": 5000,
                    },
                },
                "vendored_microw8_timems",
            )
        elif sid == "vircon32":
            register(
                {
                    "schema": "id.vm-watch/v1",
                    "descriptorId": cid,
                    "systemId": "vircon32",
                    "cartridgeId": cid,
                    "cartridgeSha256": sha,
                    "extends": "pattern:persistent-slot-counter",
                    "params": {
                        "addr": 0,
                        "type": "u32le",
                        "metric": "points",
                        "label": _sanitize_label(title, "High Score"),
                        "maxDelta": 65536,
                    },
                },
                "vendored_vircon32_storage",
            )
        elif sid == "gb" and source_id in GB_GAME_SOURCES:
            register(
                {
                    "schema": "id.vm-watch/v1",
                    "descriptorId": cid,
                    "systemId": "gb",
                    "cartridgeId": cid,
                    "cartridgeSha256": sha,
                    "extends": "pattern:persistent-slot-counter",
                    "params": {
                        "addr": 0,
                        "type": "u16le",
                        "metric": "points",
                        "label": _sanitize_label(title, "High Score"),
                        "maxDelta": 65535,
                    },
                    "lifecycle": {
                        "startWhen": {
                            "op": "lt",
                            "left": {"ref": "counter"},
                            "right": 65535,
                        }
                    },
                },
                "vendored_classic_sram",
            )
        elif sid == "gbc" and source_id in GBC_GAME_SOURCES:
            register(
                {
                    "schema": "id.vm-watch/v1",
                    "descriptorId": cid,
                    "systemId": "gbc",
                    "cartridgeId": cid,
                    "cartridgeSha256": sha,
                    "extends": "pattern:persistent-slot-counter",
                    "params": {
                        "addr": 0,
                        "type": "u16le",
                        "metric": "points",
                        "label": _sanitize_label(title, "High Score"),
                        "maxDelta": 65535,
                    },
                    "lifecycle": {
                        "startWhen": {
                            "op": "lt",
                            "left": {"ref": "counter"},
                            "right": 65535,
                        }
                    },
                },
                "vendored_classic_sram",
            )
        elif sid == "gba" and source_id in GBA_GAME_SOURCES:
            register(
                {
                    "schema": "id.vm-watch/v1",
                    "descriptorId": cid,
                    "systemId": "gba",
                    "cartridgeId": cid,
                    "cartridgeSha256": sha,
                    "extends": "pattern:persistent-slot-counter",
                    "params": {
                        "addr": 0,
                        "type": "u32le",
                        "metric": "points",
                        "label": _sanitize_label(title, "High Score"),
                        "maxDelta": 65536,
                    },
                },
                "vendored_classic_sram",
            )
        elif sid == "snes" and source_id in SNES_GAME_SOURCES:
            register(
                {
                    "schema": "id.vm-watch/v1",
                    "descriptorId": cid,
                    "systemId": "snes",
                    "cartridgeId": cid,
                    "cartridgeSha256": sha,
                    "extends": "pattern:persistent-slot-counter",
                    "params": {
                        "addr": 0,
                        "type": "u16le",
                        "metric": "points",
                        "label": _sanitize_label(title, "High Score"),
                        "maxDelta": 65535,
                    },
                },
                "vendored_classic_sram",
            )
        elif sid == "nes" and source_id not in NES_EXCLUDED_SOURCES:
            register(
                {
                    "schema": "id.vm-watch/v1",
                    "descriptorId": cid,
                    "systemId": "nes",
                    "cartridgeId": cid,
                    "cartridgeSha256": sha,
                    "extends": "pattern:persistent-slot-counter",
                    "params": {
                        "addr": 0,
                        "type": "u16le",
                        "metric": "points",
                        "label": _sanitize_label(title, "High Score"),
                        "maxDelta": 65535,
                    },
                },
                "vendored_classic_sram",
            )
        elif sid == "dos":
            register(
                {
                    "schema": "id.vm-watch/v1",
                    "descriptorId": cid,
                    "systemId": "dos",
                    "cartridgeId": cid,
                    "cartridgeSha256": sha,
                    "extends": "pattern:dos-vga-text-hud",
                    "params": {
                        "label": _sanitize_label(title, "High Score"),
                        "metric": "points",
                        "maxDelta": 50000,
                    },
                },
                "vendored_dos_vga_hud",
            )
        elif sid == "uxn" and source_id not in UXN_EXCLUDED_SOURCES:
            register(
                {
                    "schema": "id.vm-watch/v1",
                    "descriptorId": cid,
                    "systemId": "uxn",
                    "cartridgeId": cid,
                    "cartridgeSha256": sha,
                    "extends": "pattern:uxn-varvara-zp-watch",
                    "params": {
                        "scoreAddr": 0x00,
                        "scoreType": "u16be",
                        "metric": "points",
                        "label": _sanitize_label(title, "High Score"),
                        "maxDelta": 50000,
                    },
                },
                "vendored_uxn_zp",
            )
        elif sid == "genesis":
            register(
                {
                    "schema": "id.vm-watch/v1",
                    "descriptorId": cid,
                    "systemId": "genesis",
                    "cartridgeId": cid,
                    "cartridgeSha256": sha,
                    "extends": "pattern:classic-console-ram",
                    "params": {
                        "scoreAddr": 0x0000,
                        "scoreType": "u32be",
                        "metric": "points",
                        "label": _sanitize_label(title, "High Score"),
                        "maxDelta": 50000,
                    },
                },
                "vendored_classic_ram",
            )
        elif sid == "n64" and source_id not in N64_EXCLUDED_SOURCES:
            register(
                {
                    "schema": "id.vm-watch/v1",
                    "descriptorId": cid,
                    "systemId": "n64",
                    "cartridgeId": cid,
                    "cartridgeSha256": sha,
                    "extends": "pattern:classic-console-ram",
                    "params": {
                        "scoreAddr": 0x10000,
                        "scoreType": "u32be",
                        "metric": "points",
                        "label": _sanitize_label(title, "High Score"),
                        "maxDelta": 50000,
                    },
                },
                "vendored_classic_ram",
            )
        elif sid == "psx" and source_id not in PSX_EXCLUDED_SOURCES:
            register(
                {
                    "schema": "id.vm-watch/v1",
                    "descriptorId": cid,
                    "systemId": "psx",
                    "cartridgeId": cid,
                    "cartridgeSha256": sha,
                    "extends": "pattern:classic-console-ram",
                    "params": {
                        "scoreAddr": 0x20000,
                        "scoreType": "u32le",
                        "metric": "points",
                        "label": _sanitize_label(title, "High Score"),
                        "maxDelta": 50000,
                    },
                },
                "vendored_classic_ram",
            )

    generated.sort(key=lambda d: (d["systemId"], d["descriptorId"]))

    summary = {
        "generatedDescriptors": len(generated),
        "bySystem": dict(sorted(system_counts.items())),
        "byOrigin": dict(sorted(source_counts.items())),
    }
    return generated, summary


def render_module(descriptors: list[dict[str, Any]]) -> str:
    """Render deterministic, portable ESM module (zero node:* imports, zero eval)."""
    lines: list[str] = [
        "/**",
        " * Generated cryptographically SHA-pinned Option 1 (`id.vm-watch/v1`) descriptors.",
        " * Generated by: `python3 -I pkgs/id/scripts/generate_ram_watch_descriptors.py --write`",
        " * DO NOT EDIT BY HAND — regenerate deterministically from offline repo ROMs & vendored catalog.",
        " * Pure portable static ESM (Node, Browser, Cloudflare Workers `workerd` — zero `node:*`).",
        " */",
        "",
        "export const GENERATED_VENDORED_WATCH_DESCRIPTORS = Object.freeze([",
    ]
    for d in descriptors:
        body = json.dumps(d, ensure_ascii=False, separators=(", ", ": "))
        lines.append(f"  Object.freeze({body}),")
    lines.append("]);")
    lines.append("")
    return "\n".join(lines)


def _parse_args(argv: list[str] | None = None) -> argparse.Namespace:
    raw = list(sys.argv[1:] if argv is None else argv)
    parser = argparse.ArgumentParser(
        prog="generate_ram_watch_descriptors.py",
        description="Generate or check deterministic SHA-pinned RAM-watch descriptors.",
        allow_abbrev=False,
        add_help=False,
    )
    parser.add_argument(
        "-h",
        "--help",
        action="store_true",
        help="Show this help message and exit 0",
    )
    mode = parser.add_mutually_exclusive_group(required=False)
    mode.add_argument(
        "--write",
        action="store_true",
        help="Write pkgs/id-explorer/platforms/ram-watch/descriptors-vendored-generated.mjs",
    )
    mode.add_argument(
        "--check",
        action="store_true",
        help="Verify on-disk descriptors-vendored-generated.mjs matches deterministic scan",
    )
    parser.add_argument(
        "--json",
        action="store_true",
        help="Emit machine-readable JSON status and summary",
    )
    allowed_flags = frozenset({"--write", "--check", "--json", "--help", "-h"})
    for tok in raw:
        if tok == "--":
            break
        if (tok.startswith("--") or tok.startswith("-h=")) and "=" in tok:
            parser.error(f"unexpected option value syntax: {tok}")
        if tok.startswith("-") and tok not in allowed_flags:
            parser.error(f"unrecognized arguments: {tok}")
    args, unknown = parser.parse_known_args(raw)
    if unknown:
        parser.error(f"unrecognized arguments: {' '.join(unknown)}")
    if "--" in raw:
        parser.error("unrecognized arguments: --")
    if args.help:
        parser.print_help()
        raise SystemExit(0)
    if not (args.write or args.check):
        parser.error("one of the arguments --write --check is required")
    return args


def main(argv: list[str] | None = None) -> int:
    args = _parse_args(argv)
    descriptors, summary = build_descriptors(REPO_ROOT)
    rendered = render_module(descriptors)

    if args.write:
        OUT_PATH.write_text(rendered, encoding="utf-8")
        if args.json:
            print(
                json.dumps(
                    {
                        "ok": True,
                        "mode": "write",
                        "path": str(OUT_PATH.relative_to(REPO_ROOT)),
                        "summary": summary,
                    },
                    indent=2,
                )
            )
        else:
            print(
                f"RAM_WATCH_DESCRIPTORS_WROTE generated={summary['generatedDescriptors']} "
                f"systems={len(summary['bySystem'])}"
            )
        return 0

    if not OUT_PATH.is_file():
        msg = f"Missing {OUT_PATH.relative_to(REPO_ROOT)}; run --write"
        if args.json:
            print(json.dumps({"ok": False, "mode": "check", "error": msg}, indent=2))
        else:
            sys.stderr.write(f"error: {msg}\n")
        return 1

    on_disk = OUT_PATH.read_text(encoding="utf-8")
    if on_disk != rendered:
        msg = (
            f"{OUT_PATH.relative_to(REPO_ROOT)} is out of sync; "
            "run python3 -I pkgs/id/scripts/generate_ram_watch_descriptors.py --write"
        )
        if args.json:
            print(json.dumps({"ok": False, "mode": "check", "error": msg}, indent=2))
        else:
            sys.stderr.write(f"error: {msg}\n")
        return 1

    if args.json:
        print(
            json.dumps(
                {
                    "ok": True,
                    "mode": "check",
                    "path": str(OUT_PATH.relative_to(REPO_ROOT)),
                    "summary": summary,
                },
                indent=2,
            )
        )
    else:
        print(
            f"RAM_WATCH_DESCRIPTORS_OK generated={summary['generatedDescriptors']} "
            f"systems={len(summary['bySystem'])}"
        )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
