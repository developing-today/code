"""Play the complete standalone Cage Sudoku tutorial through public commands."""
from pathlib import Path
import re
import subprocess
import sys

binary = Path(sys.argv[1]).resolve(strict=True)
solution = ("set 1 2", "set 2 3", "set 4 3", "set 6 1", "set 7 2",
            "set 8 2", "set 9 1", "set 11 3", "set 13 3", "set 14 2")
commands = ("check", "cage 1", "cages", "set 0 2", "set 1 1", "set 2 2",
            "set 1 2", "clear 1", "undo", "undo", *solution,
            "check", "clear 14", "undo", "set 14 2", "restart", "quit")
run = subprocess.run([str(binary)], input="\n".join(commands) + "\n",
                     check=True, capture_output=True, text=True, timeout=20)
frames = [part.splitlines() for part in re.split(r"(?m)(?=^CAGE SUDOKU )", run.stdout)
          if part.startswith("CAGE SUDOKU ")]
assert len(frames) == len(commands) + 1 and all(len(f) == 6 for f in frames), frames
assert frames[1][-1] == "EMPTY 10", frames
assert frames[2][-1] == "CAGE 1 target=7 placed=4 cells=2,3", frames
assert frames[3][-1].count("CAGE ") == 8, frames
assert frames[4][-1] == "ERROR fixed clue", frames
assert frames[5][-1].startswith("ERROR repeated digit"), frames
assert frames[6][-1] == "ERROR cage 1 cannot reach its target", frames
assert all(frame[:-1] == frames[0][:-1] for frame in frames[1:7]), frames
assert frames[7][-1] == "PLACED" and frames[8][-1] == "CLEARED", frames
assert frames[9][:-1] == frames[7][:-1] and frames[10][:-1] == frames[0][:-1], frames
assert frames[20][0] == "CAGE SUDOKU solved" and frames[20][-1] == "SOLVED", frames
assert frames[20][1:5] == ["0:1* 1:2 2:3 3:4*", "4:3 5:4* 6:1 7:2",
                          "8:2 9:1 10:4* 11:3", "12:4* 13:3 14:2 15:1*"], frames
assert frames[21] == frames[20] and frames[22][:-1] == frames[20][:-1], frames
assert frames[23][0] == "CAGE SUDOKU playing" and frames[23][-1] == "UNDONE", frames
assert frames[24] == frames[20] and frames[25] == frames[0] and frames[26][-1] == "BYE cage-sudoku", frames
print("ID_CAGE_SUDOKU_NATIVE_OK")
