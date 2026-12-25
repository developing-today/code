"""Drive the actual standalone Tower Shift terminal binary."""
# Native stdio smoke test for `main.roc`/`build.sh` on `../roc-stdio/platform.roc`;
# invokes no Wasm guest ABI exports (see `../roc-world/ABI.md` for Wasm32 ABI v1).
from pathlib import Path
import re
import subprocess
import sys

exe = Path(sys.argv[1]).resolve(strict=True)

def solve(n, source, spare, destination):
    if n == 0:
        return []
    return (solve(n - 1, source, destination, spare) + [source + destination]
            + solve(n - 1, spare, source, destination))

commands = ("ba", "ac", "ac", *solve(3, "a", "b", "c")[1:], "ca", "4",
            *solve(4, "a", "b", "c"), "5", *solve(5, "a", "b", "c"), "restart", "quit")
run = subprocess.run([str(exe)], input="\n".join(commands) + "\n",
                     text=True, capture_output=True, check=True, timeout=20)
frames = [f.splitlines() for f in re.split(r"(?m)(?=^TOWER SHIFT )", run.stdout)
          if f.startswith("TOWER SHIFT ")]
assert len(frames) == len(commands) + 1 and all(len(frame) == 5 for frame in frames), frames
assert frames[1][:-1] == frames[0][:-1] and "empty" in frames[1][-1], frames
assert frames[3][:-1] == frames[2][:-1] and "larger disk" in frames[3][-1], frames
done = [f for f in frames if f[-1] == "SOLVED"]
assert [f[0] for f in done] == [f"TOWER SHIFT disks={n} turns={t} target={t}" for n, t in [(3,7),(4,15),(5,31)]], done
assert [f[3] for f in done] == ["C: 1 2 3", "C: 1 2 3 4", "C: 1 2 3 4 5"], done
assert frames[10][:-1] == frames[9][:-1] and frames[10][-1].startswith("Solved."), frames
assert frames[-2][0] == "TOWER SHIFT disks=5 turns=0 target=31", frames
assert frames[-1][-1] == "BYE tower-shift", frames
print("ID_TOWER_SHIFT_NATIVE_OK")

preview_commands = ("moves", "ac", "moves", *solve(3, "a", "b", "c")[1:], "moves", "quit")
preview_run = subprocess.run([str(exe)], input="\n".join(preview_commands) + "\n",
                             text=True, capture_output=True, check=True, timeout=20)
previews = [f.splitlines() for f in re.split(r"(?m)(?=^TOWER SHIFT )", preview_run.stdout)
            if f.startswith("TOWER SHIFT ")]
for index, expected in ((1, "MOVES ab, ac"), (3, "MOVES ab, ca, cb"), (10, "MOVES none")):
    assert previews[index][:-1] == previews[index-1][:-1], previews
    assert previews[index][-1] == expected, previews
print("ID_TOWER_SHIFT_MOVES_OK")

def transcript(commands):
    outcome = subprocess.run([str(exe)], input="\n".join(commands) + "\n",
                             text=True, capture_output=True, check=True, timeout=20)
    return [f.splitlines() for f in re.split(r"(?m)(?=^TOWER SHIFT )", outcome.stdout)
            if f.startswith("TOWER SHIFT ")]

stored = transcript(("4", "ab", "ac", "ab", "checkpoint", "quit"))
receipt = stored[5][-1]
assert receipt == "TS1|4|ab,ac", stored
completed = ",".join(solve(3, "a", "b", "c"))
maximum = ",".join(["ab", "ba"] * 128)
invalid = ("TS0|4|ab", "TS1|2|-", "TS1|4|", "TS1|4|ab,", "TS1|4|ab,aa",
           "TS1|4|ab,ab", "TS1|3|" + completed + ",ca", "TS1|3|" + maximum + ",ab")
restored = transcript(("load|" + receipt, *("load|" + item for item in invalid), "checkpoint",
                       "load|TS1|5|-", "checkpoint", "load|TS1|3|" + completed, "ca",
                       "load|TS1|3|" + maximum, "ab", "checkpoint", "restart", "checkpoint", "quit"))
assert restored[1][:-1] == stored[5][:-1] and restored[1][-1] == "CHECKPOINT restored", restored
for frame in restored[2:2+len(invalid)]:
    assert frame[:-1] == restored[1][:-1] and frame[-1].startswith("Invalid checkpoint"), frame
tail = restored[2+len(invalid):]
assert tail[0][-1] == receipt and tail[2][-1] == "TS1|5|-", tail
assert tail[3][3] == "C: 1 2 3" and tail[4][-1].startswith("Solved."), tail
assert tail[5][0] == "TOWER SHIFT disks=3 turns=256 target=7", tail
assert tail[5][:-1] == tail[6][:-1] and tail[6][-1].startswith("Turn limit"), tail
assert tail[7][-1] == "TS1|3|" + maximum and tail[9][-1] == "TS1|3|-", tail
print("ID_TOWER_SHIFT_CHECKPOINT_OK")

undo = transcript(("undo", "ac", "ac", "undo", "checkpoint", "load|" + receipt,
                   "undo", "checkpoint", "undo", "undo", "load|TS1|3|" + completed,
                   "undo", "ac", "restart", "undo", "quit"))
assert undo[1][:-1] == undo[0][:-1] and undo[1][-1] == "Nothing to undo.", undo
assert undo[3][:-1] == undo[2][:-1] and "larger disk" in undo[3][-1], undo
assert undo[4][:-1] == undo[0][:-1] and undo[4][-1] == "UNDONE", undo
assert undo[5][-1] == "TS1|3|-", undo
assert undo[7][0] == "TOWER SHIFT disks=4 turns=1 target=15" and undo[7][2] == "B: 1", undo
assert undo[8][-1] == "TS1|4|ab" and undo[9][-1] == "UNDONE", undo
assert undo[10][-1] == "Nothing to undo." and undo[11][3] == "C: 1 2 3", undo
assert undo[12][0] == "TOWER SHIFT disks=3 turns=6 target=7" and undo[12][-1] == "UNDONE", undo
assert undo[13][3] == "C: 1 2 3" and undo[13][-1] == "SOLVED", undo
assert undo[15][:-1] == undo[0][:-1] and undo[15][-1] == "Nothing to undo.", undo
print("ID_TOWER_SHIFT_UNDO_OK")

for size in (3, 4, 5):
    expected = solve(size, "a", "b", "c")
    steps = tuple(command for move in expected for command in ("hint", move))
    games = transcript((str(size), *steps, "hint", "quit"))
    for ordinal, move in enumerate(expected):
        index = 2 + 2 * ordinal
        assert games[index][:-1] == games[index - 1][:-1], games
        assert games[index][-1] == "HINT " + move, games
    assert games[-3][-1] == "SOLVED" and games[-2][-1] == "HINT none: stack is already on C", games

detour = ("bc", "ab", "cb", "ac", "ba", "bc", "ac")
steps = tuple(command for move in detour for command in ("hint", move))
games = transcript(("ab", *steps, "load|TS1|3|" + maximum, "hint", "quit"))
assert [frame[-1] for frame in games if frame[-1].startswith("HINT ")] == [
    *("HINT " + move for move in detour), "HINT none: turn limit reached"
], games
assert games[-4][-1] == "SOLVED", games
assert games[-2][:-1] == games[-3][:-1], games
print("ID_TOWER_SHIFT_HINT_OK")
