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

hint_commands = ("hint", "1213", "hint", "hint", "1122", "hint", "summit", "hint", "quit")
hint_result = subprocess.run([str(exe)], input="\n".join(hint_commands) + "\n",
                             capture_output=True, text=True, check=True, timeout=20)
hints = [frame.splitlines() for frame in re.split(r"(?m)(?=^FESTIVAL )", hint_result.stdout)
         if frame.startswith("FESTIVAL ")]
assert len(hints) == len(hint_commands) + 1, hints
assert hints[1][:-1] == hints[0][:-1], hints
assert hints[1][-1] == "Try 1111: consistent with the clues so far.", hints
assert hints[3][:-1] == hints[2][:-1] and hints[4] == hints[3], hints
guess = re.fullmatch(r"Try ([1-6]{4}): consistent with the clues so far\.", hints[3][-1])
assert guess is not None, hints
candidate, prior = guess.group(1), "1213"
exact = sum(a == b for a, b in zip(candidate, prior))
overlap = sum(min(candidate.count(digit), prior.count(digit)) for digit in "123456")
assert (exact, overlap - exact) == (1, 2), hints
assert hints[6][:-1] == hints[5][:-1] and hints[6][-1] == "Hints are only available during a round.", hints
assert hints[8][-1] == hints[1][-1], hints
print("ID_FESTIVAL_FLAGS_HINT_OK")
