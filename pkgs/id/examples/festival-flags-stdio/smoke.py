"""Exercise each Festival Flags round through the native terminal interface."""
from pathlib import Path
import re
import subprocess
import sys

exe = Path(sys.argv[1]).resolve(strict=True)
commands = ("1213", "12é", "1122", "6666", "orchard", "4356", "summit",
            *("6666",) * 10, "restart", "quit")
result = subprocess.run([str(exe)], input="\n".join(commands) + "\n",
                        capture_output=True, text=True, check=True, timeout=20)
frames = [frame.splitlines() for frame in re.split(r"(?m)(?=^FESTIVAL )", result.stdout)
          if frame.startswith("FESTIVAL ")]
assert len(frames) == len(commands) + 1, frames
assert frames[0][1] == "Playing | Remaining 10", frames
assert frames[1][1:3] == ["Playing | Remaining 9", "1213: exact 1, misplaced 2"], frames
assert frames[2][:-1] == frames[1][:-1] and "four digits" in frames[2][-1], frames
assert all(not any(line.startswith("Flags were ") for line in f) for f in frames[:3]), frames
assert frames[3][1] == "Won | Remaining 8" and "Flags were 1122" in frames[3], frames
assert frames[4][:-1] == frames[3][:-1] and frames[4][-1].startswith("Round finished"), frames
assert frames[5][:2] == ["FESTIVAL orchard", "Playing | Remaining 10"], frames
assert frames[6][1] == "Won | Remaining 9", frames
assert frames[17][:2] == ["FESTIVAL summit", "Lost | Remaining 0"], frames
assert "Flags were 5251" in frames[17], frames
assert frames[18][:2] == ["FESTIVAL summit", "Playing | Remaining 10"], frames
assert frames[19][-1] == "BYE festival-flags", frames
print("ID_FESTIVAL_FLAGS_NATIVE_OK")
