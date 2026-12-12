#!/usr/bin/env python3
# check_declarations.py — validate the fantasy-console platform
# declarations against the platform-declaration format (IDEA-0524)
# and audit the chip8 app's scanned footprint against chip8.toml
# (IDEA-0491, issue #18846).
#
# Command-line contract (#3352): this script takes NO arguments.
# Anything on the command line is a usage error (exit 2) decided
# before any file is read. Exit 0 prints CHECK_OK; exit 1 prints
# one FAIL line per violated check.

import re
import sys
import tomllib
from pathlib import Path

HERE = Path(__file__).resolve().parent
ID_ROOT = HERE.parents[1]

failures = []


def check(cond, message):
    if not cond:
        failures.append(message)


def load(name):
    with open(HERE / name, "rb") as fh:
        return tomllib.load(fh)


def check_format(decl, label):
    check(decl.get("format_version") == 1, f"{label}: format_version must be 1")
    check(decl.get("kind") == "platform", f"{label}: kind must be 'platform'")
    check(
        decl.get("provenance") == "host-attested-catalogue",
        f"{label}: provenance must be 'host-attested-catalogue'",
    )
    check(
        isinstance(decl.get("version"), int) and decl["version"] >= 1,
        f"{label}: version must be a positive integer (forward-only)",
    )
    check(
        isinstance(decl.get("epoch"), int) and decl["epoch"] >= 1,
        f"{label}: epoch must be a positive integer (forward-only)",
    )
    check(
        isinstance(decl.get("components"), dict) and len(decl["components"]) >= 3,
        f"{label}: at least three components must be declared",
    )
    caps = decl.get("capabilities", {})
    check(
        isinstance(caps.get("required"), list) and len(caps["required"]) >= 1,
        f"{label}: capabilities.required must be a non-empty list",
    )
    check(
        isinstance(caps.get("optional"), list),
        f"{label}: capabilities.optional must be a list",
    )
    check(
        isinstance(decl.get("companions"), list),
        f"{label}: companions must be a list (empty when the shape has none)",
    )
    perf = decl.get("performance", {})
    check(
        isinstance(perf.get("class"), str) and perf["class"].startswith("ecs-"),
        f"{label}: performance.class must name an ECS performance class",
    )
    # Every optional specialization must be an optional capability.
    spec_optional = set(decl.get("specializations", {}).get("optional", []))
    check(
        spec_optional <= set(caps.get("optional", [])),
        f"{label}: specializations.optional must be a subset of capabilities.optional",
    )


def main(argv):
    if argv:
        print("usage: check_declarations.py  (takes no arguments)", file=sys.stderr)
        return 2

    wasm4 = load("wasm4.toml")
    chip8 = load("chip8.toml")
    check_format(wasm4, "wasm4")
    check_format(chip8, "chip8")

    # WASM-4's fixed contract (public spec, wasm4.org).
    d = wasm4["components"]["display"]
    check(
        (d["width"], d["height"], d["palette_colors"]) == (160, 160, 4),
        "wasm4: display must be 160x160 with a 4-colour palette",
    )
    check(
        wasm4["components"]["memory"]["bytes"] == 65536,
        "wasm4: linear memory must be 64 KiB",
    )
    check(
        wasm4["components"]["cartridge"]["max_bytes"] == 65536,
        "wasm4: cartridge cap must be 64 KiB",
    )
    check(
        wasm4["components"]["storage"]["bytes"] == 1024,
        "wasm4: disk storage must be 1024 bytes",
    )
    inp = wasm4["components"]["input"]
    check(
        inp["players"] == 4 and inp["buttons_per_pad"] == 6,
        "wasm4: four gamepads of six buttons (d-pad + two actions)",
    )
    check(
        wasm4["components"]["netplay"]["max_players"] == 4,
        "wasm4: netplay must seat the same four players",
    )

    # CHIP-8's caps must equal the constants the app itself runs
    # with, re-derived from apps/chip8/game/Game.roc.
    game_src = (ID_ROOT / "apps" / "chip8" / "game" / "Game.roc").read_text()

    def roc_const(name):
        m = re.search(rf"^{name} = (\d+)(?:\s|#|$)", game_src, re.MULTILINE)
        return int(m.group(1)) if m else None

    mem = chip8["components"]["memory"]
    check(mem["bytes"] == roc_const("mem_size") == 4096, "chip8: RAM must match Game.roc mem_size (4096)")
    check(mem["rom_base"] == roc_const("rom_base") == 512, "chip8: rom_base must match Game.roc (0x200)")
    check(mem["font_base"] == roc_const("font_base") == 80, "chip8: font_base must match Game.roc (0x050)")
    disp = chip8["components"]["display"]
    check(
        (disp["width"], disp["height"]) == (roc_const("fb_w"), roc_const("fb_h")) == (64, 32),
        "chip8: framebuffer must match Game.roc fb_w/fb_h (64x32)",
    )
    check(
        roc_const("fb_len") == disp["width"] * disp["height"],
        "chip8: Game.roc fb_len must be width*height",
    )

    # The chip8 audit: the app's scanned footprint — its manifest
    # purity/permissions and the pure core's imports — must be a
    # subset of the declaration's required capability set, and the
    # declaration must not promise capabilities the app never uses.
    with open(ID_ROOT / "apps" / "chip8" / "app.toml", "rb") as fh:
        app = tomllib.load(fh)
    check(
        app["platforms"]["purity"] == "pure" and app["platforms"]["permissions"] == [],
        "chip8 app: app.toml must stay purity='pure' with no permissions",
    )
    imports = sorted(set(re.findall(r"^import (lib\.\w+)$", game_src, re.MULTILINE)))
    check(
        imports == ["lib.RocJson", "lib.Screen"],
        f"chip8 app: Game.roc imports changed ({imports}); re-audit the declaration",
    )
    used = {"display.framebuffer", "input.keypad", "timer.delay", "timer.sound", "audio.beep"}
    declared = set(chip8["capabilities"]["required"])
    check(used <= declared, f"chip8: used capabilities not declared: {sorted(used - declared)}")
    check(declared <= used, f"chip8: declared capabilities the app never uses: {sorted(declared - used)}")
    check(
        chip8["capabilities"]["optional"] == [],
        "chip8: no optional capabilities — the contract is fixed",
    )

    if failures:
        for failure in failures:
            print(f"FAIL {failure}")
        return 1
    print("CHECK_OK wasm4 + chip8 declarations valid; chip8 footprint == declared set")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
