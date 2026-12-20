"""Exercise the native terminal application through its public commands."""

from pathlib import Path
import re
import subprocess
import sys

commands = ("hint", "swap 5 6", "swap 1 7", "restart", "quit")
native = Path(sys.argv[1]).resolve(strict=True)
result = subprocess.run(
    [str(native)], input="\n".join(commands) + "\n", check=True,
    capture_output=True, text=True, timeout=20,
)
frames = [part.splitlines() for part in
          re.split(r"(?m)(?=^PRISM MATCH )", result.stdout)
          if part.startswith("PRISM MATCH ")]
assert len(frames) == len(commands) + 1, frames
fresh, hint, refused, played, restarted, bye = frames
assert all(len(frame) == 8 for frame in frames), frames
assert fresh[0] == "PRISM MATCH ready cleared=0", fresh
assert hint[:-1] == fresh[:-1] and hint[-1] == "HINT swap 1 7", hint
assert refused[:-1] == fresh[:-1] and refused[-1].startswith("ERROR swap refused"), refused
assert played[0] == "PRISM MATCH ready cleared=3" and played[-1] == "CLEARED 3 in 1 wave(s)", played
assert all(item.split(":")[1] in "123456" for row in played[1:7] for item in row.split()), played
assert restarted == fresh and bye[-1] == "BYE prism-match", (restarted, bye)
print("ID_PRISM_STDIO_OK")
