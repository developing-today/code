"""Play the complete standalone Cage Sudoku tutorial through public commands."""
# Subprocess stdin/stdout smoke harness for the native `roc-stdio` binary;
# invokes no `roc_init`/`roc_update`/`roc_view` callbacks or Wasm32 guest ABI
# exports directly (see `../roc-stdio/platform.roc`, `../roc-stdio/README.md`,
# and `../roc-world/ABI.md`).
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

large_solution = [1 + ((row * 3 + row // 3 + col) % 9)
                  for row in range(9) for col in range(9)]
large_blanks = [i for i in range(81) if i == 0 or i % 9 in (1, 4, 6, 8)]
fill = tuple(f"set {i} {large_solution[i]}" for i in large_blanks)
commands = ("puzzle 9", "check", "cage 0", "cages", "set 0 2", "set 79 7",
            "set 81 1", "set 80 8", "undo", *fill, "restart", "puzzle 6", "puzzle 4", "quit")
run = subprocess.run([str(binary)], input="\n".join(commands) + "\n",
                     check=True, capture_output=True, text=True, timeout=20)
large = [part.splitlines() for part in re.split(r"(?m)(?=^CAGE SUDOKU )", run.stdout)
         if part.startswith("CAGE SUDOKU ")]
won_at = 9 + len(fill)
assert len(large) == len(commands) + 1, large
assert len(large[0]) == 6 and all(len(f) == 11 for f in large[1:won_at + 3]), large
assert large[2][-1] == "EMPTY 37" and large[3][-1] == "CAGE 0 target=3 placed=0 cells=0,1", large
assert large[4][-1].count("CAGE ") == 36, large
assert large[5][-1].startswith("ERROR repeated digit") and large[6][-1] == "ERROR fixed clue", large
assert large[7][-1] == "ERROR cell or digit out of range", large
assert all(f[:-1] == large[1][:-1] for f in large[2:8]), large
assert "80:8" in large[8][9] and large[9][:-1] == large[1][:-1], large
assert large[won_at][0] == "CAGE SUDOKU solved" and large[won_at][-1] == "SOLVED", large
actual = [int(cell.split(":")[1].rstrip("*")) for row in large[won_at][1:10] for cell in row.split()]
assert actual == large_solution, actual
assert large[won_at + 1] == large[1], large
assert large[won_at + 2][:-1] == large[1][:-1] and large[won_at + 2][-1].startswith("ERROR"), large
assert large[won_at + 3] == large[0] and large[-1][-1] == "BYE cage-sudoku", large
print("ID_CAGE_SUDOKU_NINE_OK")

four = "CS1:4:1204040000404001"
nine = "CS1:9:" + "".join(str(d) for d in large_solution)
partial_nine = "CS1:9:" + "".join(
    "0" if i in large_blanks else str(d) for i, d in enumerate(large_solution)
)
commands = (
    "set 1 2", "save", "set 2 3", "load CS1:4:2204040000404001", "undo", "save",
    "load " + nine, "check", "save", "undo", "puzzle 4", "load " + nine + "0",
    "load CS1:4:1104040000404001", "load CS1:4:1024040000404001",
    "load CS1:04:1204040000404001", "load CS1:4:120404000040400x",
    "load " + partial_nine, "check", "save", "load " + four, "undo", "save", "quit",
)
run = subprocess.run([str(binary)], input="\n".join(commands) + "\n",
                     check=True, capture_output=True, text=True, timeout=20)
saved = [part.splitlines() for part in re.split(r"(?m)(?=^CAGE SUDOKU )", run.stdout)
         if part.startswith("CAGE SUDOKU ")]
assert len(saved) == len(commands) + 1, saved
assert saved[2][-1] == saved[6][-1] == "SAVE " + four, saved
assert saved[4][:-1] == saved[3][:-1] and saved[4][-1] == "ERROR invalid checkpoint", saved
assert saved[5][:-1] == saved[1][:-1] and saved[5][-1] == "UNDONE", saved
assert saved[7][0] == "CAGE SUDOKU solved" and saved[7][-1] == "RESTORED", saved
assert saved[8][-1] == "SOLVED" and saved[9][-1] == "SAVE " + nine, saved
assert saved[10][-1] == "Nothing to undo.", saved
assert saved[11] == frames[0], saved
assert all(f[:-1] == saved[11][:-1] and f[-1] == "ERROR invalid checkpoint" for f in saved[12:17]), saved
assert saved[17][:-1] == large[1][:-1] and saved[17][-1] == "RESTORED", saved
assert saved[18][-1] == "EMPTY 37" and saved[19][-1] == "SAVE " + partial_nine, saved
assert saved[20][:-1] == saved[1][:-1] and saved[21][-1] == "Nothing to undo.", saved
assert saved[22][-1] == "SAVE " + four and saved[23][-1] == "BYE cage-sudoku", saved
print("ID_CAGE_SUDOKU_CHECKPOINT_OK")

commands = ("candidates 1", "save", "undo", "set 1 2", "candidates 1", "undo",
            "candidates 0", "candidates nope", "candidates 16", "puzzle 9",
            "candidates 4", "candidates 81", "quit")
run = subprocess.run([str(binary)], input="\n".join(commands) + "\n",
                     check=True, capture_output=True, text=True, timeout=20)
preview = [part.splitlines() for part in re.split(r"(?m)(?=^CAGE SUDOKU )", run.stdout)
           if part.startswith("CAGE SUDOKU ")]
assert len(preview) == len(commands) + 1, preview
assert preview[1][-1] == "CANDIDATES 1: 2" and preview[1][:-1] == preview[0][:-1], preview
assert preview[2][-1] == "SAVE CS1:4:1004040000404001" and preview[3][-1] == "Nothing to undo.", preview
assert preview[5][:-1] == preview[4][:-1] and "Clear the cell" in preview[5][-1], preview
assert preview[6][-1] == "UNDONE" and preview[6][:-1] == preview[0][:-1], preview
assert [f[-1] for f in preview[7:10]] == ["ERROR fixed clue", "ERROR expected a cell index",
                                           "ERROR cell out of range"], preview
assert preview[11][-1] == "CANDIDATES 4: 5" and preview[11][:-1] == preview[10][:-1], preview
assert preview[12][-1] == "ERROR cell out of range", preview
print("ID_CAGE_SUDOKU_CANDIDATES_OK")
