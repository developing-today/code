"""Exercise actual journal reading, a mistaken hypothesis, and a solve."""
from pathlib import Path
import re
import subprocess
import sys

binary = Path(sys.argv[1]).resolve(strict=True)
commands = ("journal", "words", "submit", "set X water", "set A seed", "set B seed",
            "set B water", "set C grow", "set D sun", "submit", "clear A", "clear B",
            "set A water", "set B seed", "submit", "clear D", "restart", "quit")
def play(commands):
    run = subprocess.run([str(binary)], input="\n".join(commands) + "\n",
                     text=True, check=True, capture_output=True, timeout=20)
    frames = [block.splitlines() for block in re.split(r"(?m)(?=^LEXICON LEDGER )", run.stdout)
              if block.startswith("LEXICON LEDGER ")]
    assert len(frames) == len(commands) + 1 and all(len(f) == 3 for f in frames), frames
    return frames

frames = play(commands)
assert frames[0][:2] == ["LEXICON LEDGER reading", "A=- B=- C=- D=-"], frames
assert all(anchor in frames[1][-1] for anchor in ("A: This", "cistern", "sowing pouch", "rising disk", "B C:")), frames
assert frames[2][-1] == "seed, sun, water, grow", frames
assert frames[3][-1] == "Assign all four marks first." and frames[4][:-1] == frames[0][:-1], frames
assert frames[6][:-1] == frames[5][:-1] and frames[6][-1].startswith("That word is already assigned."), frames
assert frames[10][:-1] == frames[9][:-1] and frames[10][-1] == "Not quite. Revisit the journal.", frames
assert frames[15][:2] == ["LEXICON LEDGER solved", "A=water B=seed C=grow D=sun"], frames
assert frames[16][:-1] == frames[15][:-1] and frames[16][-1].startswith("This journal is solved."), frames
assert frames[17] == frames[0] and frames[18][-1] == "BYE lexicon-ledger", frames
print("ID_LEXICON_LEDGER_NATIVE_OK")

editions = play(("set A water", "observatory", "journal", "submit", "set A sun",
                 "set B grow", "set C seed", "set D water", "submit", "garden",
                 "set B seed", "set C grow", "set D sun", "submit", "observatory",
                 "restart", "garden", "observatory", "quit"))
assert editions[2][:2] == ["LEXICON LEDGER Observatory reading", "A=- B=- C=- D=-"], editions
assert "C B: On a sequence" in editions[3][-1] and "A D:" in editions[3][-1], editions
assert editions[4][-1] == "Assign all four marks first.", editions
assert editions[9][:2] == ["LEXICON LEDGER Observatory solved", "A=sun B=grow C=seed D=water"], editions
assert editions[10][:-1] == editions[1][:-1], editions
assert editions[14][:2] == ["LEXICON LEDGER solved", "A=water B=seed C=grow D=sun"], editions
assert editions[15][:-1] == editions[9][:-1], editions
assert editions[16][:-1] == editions[2][:-1] and editions[17][:-1] == editions[14][:-1], editions
assert editions[18][:-1] == editions[2][:-1] and editions[19][-1] == "BYE lexicon-ledger", editions
print("ID_LEXICON_LEDGER_EDITIONS_OK")
