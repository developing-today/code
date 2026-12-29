#!/usr/bin/env python3
"""Select the UTC day for the existing native Daily Lexicon binary."""
# Drives the native x64musl `daily-lexicon` binary built on the 3-callback
# stdio ABI (`roc_init`, `roc_update`, `roc_view`) in `../roc-stdio/platform.roc`
# (distinct from the 16-export wasm32 `plaza_*` ABI in `../roc-world/ABI.md`
# and the 14-export wasm32 `web_*` ABI in `../roc-web-wasm/ABI.md`).
import argparse
from pathlib import Path
import subprocess
import sys
import time

parser = argparse.ArgumentParser(allow_abbrev=False)
parser.add_argument("--day", type=int, default=None, help="override the UTC day index for practice")
parser.add_argument("--binary", type=Path, default=Path(__file__).with_name("daily-lexicon"))
args = parser.parse_args()
day = args.day if args.day is not None else int(time.time()) // 86400
if not 0 <= day <= (1 << 64) - 1:
    parser.error("day must fit a nonnegative 64-bit integer")
binary = args.binary.resolve()
if not binary.is_file():
    parser.error("native binary missing; build the terminal example through Fleet")
with subprocess.Popen([str(binary)], stdin=subprocess.PIPE, text=True) as game:
    assert game.stdin is not None
    try:
        game.stdin.write(f"day {day}\n")
        game.stdin.flush()
        for line in sys.stdin:
            game.stdin.write(line)
            game.stdin.flush()
            if line.split() == ["quit"]:
                break
    except BrokenPipeError:
        pass
    finally:
        try:
            game.stdin.close()
        except BrokenPipeError:
            pass
    raise SystemExit(game.wait())
