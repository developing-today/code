"""Play the standalone Orb Merge terminal game using its public commands."""
from pathlib import Path
import re
import subprocess
import sys

native = Path(sys.argv[1]).resolve(strict=True)

def play(commands):
    run = subprocess.run([str(native)], input="\n".join(commands) + "\n",
                         text=True, check=True, capture_output=True, timeout=20)
    frames = [part.splitlines() for part in re.split(r"(?m)(?=^ORB MERGE )", run.stdout)
              if part.startswith("ORB MERGE ")]
    assert len(frames) == len(commands) + 1 and all(len(f) == 17 for f in frames), frames
    return frames

frames = play(("seed 2", "next", "drop 801", "seed 18446744073709551616", "drop 200", "orbs",
               "drop 200", "orbs", "next", "restart", "next", "quit"))
assert frames[1][0] == "ORB MERGE playing turns=0 score=0 best=0", frames
assert frames[2][-1] == "NEXT 2 2 3", frames
assert frames[3][:-1] == frames[4][:-1] == frames[1][:-1], frames
assert "ERROR column" in frames[3][-1] and frames[4][-1] == "ERROR invalid seed", frames
assert frames[5][-1] == "DROPPED" and frames[6][-1] == "ORBS 1:t2@200,845", frames
assert any("2" in row for row in frames[5][1:-1]), frames
assert frames[7][0] == "ORB MERGE playing turns=2 score=9 best=3" and frames[7][-1] == "MERGED tier=3", frames
assert frames[8][-1] == "ORBS 1:t3@200,790" and frames[9][-1].startswith("NEXT 3 "), frames
assert frames[10] == frames[1] and frames[11] == frames[2] and frames[12][-1] == "BYE orb-merge", frames

stack = play(("seed 2",) + ("drop 400",) * 70 + ("next", "restart", "quit"))
blocked = next(i for i, frame in enumerate(stack) if frame[-1].startswith("TOP OUT:"))
assert stack[blocked][0].startswith("ORB MERGE top_out ") and stack[blocked][1:-1] == stack[blocked - 1][1:-1], stack[blocked]
assert stack[blocked + 1][-1] == "ERROR run ended; use restart", stack[blocked + 1]
assert stack[-4][-1] == "ERROR run ended; use restart" and stack[-3][-1] == "NEXT unavailable", stack[-4:]
assert stack[-2] == frames[1] and stack[-1][-1] == "BYE orb-merge"
print("ID_ORB_MERGE_NATIVE_OK")
