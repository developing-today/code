"""Exercise the native terminal application through its public commands."""

from pathlib import Path
import re
import subprocess
import sys

commands = ("word 4 5", "word 12 7", "e", "e", "word 7 12", "restart", "quit")
native = Path(sys.argv[1]).resolve(strict=True)
result = subprocess.run(
    [str(native)], input="\n".join(commands) + "\n", check=True,
    capture_output=True, text=True, timeout=20,
)
frames = [part.splitlines() for part in
          re.split(r"(?m)(?=^AXIOM BLOCKS )", result.stdout)
          if part.startswith("AXIOM BLOCKS ")]
assert len(frames) == len(commands) + 1, frames
fresh, invalid, rule, first, won, locked, restarted, bye = frames
assert fresh[0] == "AXIOM BLOCKS playing rules=2", fresh
assert invalid[:-1] == fresh[:-1] and invalid[-1] == "ERROR word shift refused", invalid
assert rule[0] == "AXIOM BLOCKS playing rules=3" and "7:GOAL" in rule[2], rule
assert first[1] == "AVATAR@11 CRATE@12 GATE@12", first
assert won[0] == "AXIOM BLOCKS won rules=3" and won[1] == "AVATAR@12 CRATE@13 GATE@12", won
assert locked[:-1] == won[:-1] and locked[-1].startswith("Already won"), locked
assert restarted == fresh and bye[-1] == "BYE axiom-blocks", (restarted, bye)
print("ID_AXIOM_STDIO_OK")
