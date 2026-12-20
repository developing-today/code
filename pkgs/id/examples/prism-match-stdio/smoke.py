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

dead = "123456345612561234123456345612561234"
recover_commands = ("shuffle", "layout 1", "layout " + dead, "hint", "shuffle", "hint", "restart", "quit")
recover_run = subprocess.run(
    [str(native)], input="\n".join(recover_commands) + "\n", check=True,
    capture_output=True, text=True, timeout=20,
)
recovery = [part.splitlines() for part in
            re.split(r"(?m)(?=^PRISM MATCH )", recover_run.stdout)
            if part.startswith("PRISM MATCH ")]
assert len(recovery) == len(recover_commands) + 1, recovery
assert recovery[1][:-1] == recovery[2][:-1] == recovery[0][:-1], recovery
assert recovery[1][-1] == "Board already has a legal swap.", recovery
assert recovery[2][-1] == "ERROR layout needs 36 digits from 1 to 6", recovery
assert recovery[3][-1] == "PRACTICE layout loaded", recovery
assert recovery[4][:-1] == recovery[3][:-1] and recovery[4][-1].startswith("No legal swaps."), recovery
assert recovery[5][-1] == "SHUFFLED: legal swap available.", recovery
tiles = [item.split(":")[1] for row in recovery[5][1:7] for item in row.split()]
assert sorted(tiles) == sorted(dead) and "".join(tiles) != dead, recovery
assert recovery[6][:-1] == recovery[5][:-1] and recovery[6][-1].startswith("HINT swap "), recovery
assert recovery[7] == recovery[0] and recovery[8][-1] == "BYE prism-match", recovery
print("ID_PRISM_NATIVE_SHUFFLE_OK")
