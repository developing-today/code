"""Inspect fixture bids without calling a service or placing bids."""
# Native stdio smoke test for `main.roc`/`build.sh` on `../roc-stdio/platform.roc`;
# invokes no Wasm guest ABI exports (see `../roc-world/ABI.md` for Wasm32 ABI v1).
from pathlib import Path
import re
import subprocess
import sys

exe = Path(sys.argv[1]).resolve(strict=True)
commands = ("row|c|Red Loom|150|3", "row|a|Blue Cart|100|1", "row|b|Oak Guild|150|2",
            "page|1|1", "row|b|Duplicate|200|7", "row|d|Duplicate receipt|900|3",
            "page|0|33", "page|4294967295|2", "page|0|4", "clear", "quit")
run = subprocess.run([str(exe)], input="\n".join(commands) + "\n",
                     text=True, capture_output=True, check=True, timeout=20)
frames = [part.splitlines() for part in re.split(r"(?m)(?=^AUCTION )", run.stdout)
          if part.startswith("AUCTION ")]
assert len(frames) == len(commands) + 1, frames
assert frames[0][0] == "AUCTION total=0 offset=0 more=no", frames
assert frames[3][1:4] == ["1. Oak Guild 150 (leading)", "2. Red Loom 150", "3. Blue Cart 100"], frames
assert frames[4] == ["AUCTION total=3 offset=1 more=yes", "2. Red Loom 150", "PAGE"], frames
assert frames[5][:-1] == frames[6][:-1] == frames[7][:-1] == frames[4][:-1], frames
assert [frames[i][-1] for i in (5,6,7)] == ["ERROR duplicate bid ID", "ERROR duplicate receipt sequence", "ERROR invalid page size"], frames
assert frames[8] == ["AUCTION total=3 offset=4294967295 more=no", "PAGE"], frames
assert frames[9][1:4] == frames[3][1:4] and frames[10][0] == frames[0][0], frames
print("ID_AUCTION_INSPECTOR_NATIVE_OK")
