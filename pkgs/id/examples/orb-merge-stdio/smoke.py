"""Play the standalone Orb Merge terminal game using its public commands."""
# Native stdio smoke test for `main.roc`/`build.sh` on `../roc-stdio/platform.roc`;
# invokes no Wasm guest ABI exports (see `../roc-world/ABI.md` for Wasm32 ABI v1).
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

checkpoint = "OM1:2:200,200:-"
saved = play(("seed 2", "drop 200", "drop 200", "save", "undo", "save",
              "load " + checkpoint, "next", "load OM1:2:200,200:400",
              "load OM1:02:200,200:-", "load OM1:2:200,801:-", "save",
              "undo", "undo", "undo", "quit"))
assert saved[4][-1] == saved[12][-1] == "SAVE " + checkpoint, saved
assert saved[5][:-1] == frames[5][:-1] and saved[5][-1] == "UNDID last drop.", saved
assert saved[6][-1] == "SAVE OM1:2:200:-", saved
assert saved[7][:-1] == frames[7][:-1] and saved[7][-1] == "RESTORED" and saved[8] == frames[9], saved
assert all(f[:-1] == saved[7][:-1] and f[-1] == "ERROR invalid checkpoint" for f in saved[9:12]), saved
assert saved[13] == saved[5] and saved[14][:-1] == frames[1][:-1], saved
assert saved[15][-1] == "Nothing to undo." and saved[16][-1] == "BYE orb-merge", saved

rewind = play(("seed 2",) + ("drop 400",) * (blocked - 1) +
              ("save", "undo", "save", "drop 400", "save", "quit"))
top = rewind[blocked + 1][-1].removeprefix("SAVE ")
assert top.startswith("OM1:2:") and top.endswith(":400"), rewind[blocked + 1]
assert rewind[blocked + 2][:-1] == stack[blocked - 1][:-1], rewind[blocked + 2]
assert rewind[blocked + 2][-1] == "UNDID top-out.", rewind[blocked + 2]
assert rewind[blocked + 3][-1] == "SAVE " + top.rsplit(":", 1)[0] + ":-"
assert rewind[blocked + 5][-1] == "SAVE " + top, rewind[blocked + 5]
resumed = play(("load " + top, "undo", "drop 400", "save", "quit"))
assert resumed[1][:-1] == stack[blocked][:-1] and resumed[1][-1] == "RESTORED", resumed
assert resumed[2] == rewind[blocked + 2] and resumed[4][-1] == "SAVE " + top, resumed
print("ID_ORB_NATIVE_CHECKPOINT_OK")

scouted = play(("seed 2", "scout 801", "scout 200", "save", "next", "drop 200",
                "scout 200", "next", "drop 200", "undo", "save", "quit"))
assert scouted[2][-1].startswith("SCOUT: ERROR column") and scouted[2][:-1] == frames[1][:-1], scouted
assert scouted[3][-1].startswith("SCOUT: DROPPED; points +") and scouted[3][:-1] == frames[1][:-1], scouted
assert scouted[4][-1] == "SAVE OM1:2:-:-" and scouted[5] == frames[2], scouted
assert scouted[6] == frames[5], scouted
assert scouted[7][-1] == "SCOUT: MERGED tier=3; points +9" and scouted[7][:-1] == frames[5][:-1], scouted
assert scouted[8][-1].startswith("NEXT 2 ") and scouted[9] == frames[7], scouted
assert scouted[10][:-1] == frames[5][:-1] and scouted[11][-1] == "SAVE OM1:2:200:-", scouted

near_top = play(("load " + top.rsplit(":", 1)[0] + ":-",
                 "scout 400", "save", "drop 400", "scout 400", "save", "quit"))
assert near_top[2][-1].startswith("SCOUT: TOP OUT:") and near_top[2][:-1] == near_top[1][:-1], near_top
assert near_top[3][-1] == "SAVE " + top.rsplit(":", 1)[0] + ":-", near_top
assert near_top[4][:-1] == stack[blocked][:-1] and near_top[5][:-1] == near_top[4][:-1], near_top
assert near_top[5][-1] == "SCOUT: ERROR run ended; use restart" and near_top[6][-1] == "SAVE " + top, near_top
print("ID_ORB_SCOUT_OK")
