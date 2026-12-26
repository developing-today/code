"""Exercise marked guesses, daily selection and terminal outcomes."""
# Subprocess stdin/stdout smoke harness for the native `roc-stdio` binary;
# invokes no `roc_init`/`roc_update`/`roc_view` callbacks or Wasm32 guest ABI
# exports directly (see `../roc-stdio/platform.roc`, `../roc-stdio/README.md`,
# and `../roc-world/ABI.md`).
from pathlib import Path
import re
import subprocess
import sys
import time

native = Path(sys.argv[1]).resolve(strict=True)

def play(commands):
    run = subprocess.run([str(native)], input="\n".join(commands) + "\n",
                         text=True, check=True, capture_output=True, timeout=20)
    frames = [chunk.splitlines() for chunk in re.split(r"(?m)(?=^DAILY LEXICON )", run.stdout)
              if chunk.startswith("DAILY LEXICON ")]
    assert len(frames) == len(commands) + 1 and all(len(f) == 8 for f in frames), frames
    return frames

won = play(("day 1", "AMBER", "guess amber", "guess apart", "crane", "restart",
            "day 18446744073709551616", "quit"))
assert won[1][0] == "DAILY LEXICON day=1 playing remaining=6", won
assert won[2][:-1] == won[1][:-1] and won[2][-1].startswith("ERROR guess"), won
assert won[3][1] == "amber  =...~" and "apart" not in "\n".join(won[3]), won
assert won[4][0] == "DAILY LEXICON day=1 won remaining=4" and won[4][-1] == "SOLVED", won
assert won[5][:-1] == won[4][:-1] and won[5][-1].startswith("Round finished."), won
assert won[6] == won[1] and won[7][:-1] == won[1][:-1] and won[7][-1].startswith("ERROR"), won
assert won[8][-1] == "BYE daily-lexicon", won

lost = play(("day 0", "allee") + ("crane",) * 5 + ("crane", "quit"))
assert lost[2][1] == "allee  =..=." and "amber" not in "\n".join(lost[2]), lost
assert lost[7][0] == "DAILY LEXICON day=0 lost remaining=0" and lost[7][-1] == "OUT OF GUESSES: amber", lost
assert lost[8][:-1] == lost[7][:-1] and lost[8][-1].startswith("Round finished."), lost

checkpoint = play(("day 1", "save", "amber", "save", "share", "apart", "save",
                   "day 2", "load DL1:1:amber", "load DL1:1:amber,apart",
                   "load DL1:1:amber,apart,crane", "load DL1:01:amber",
                   "load DL1:1:amber,", "load DL2:1:amber", "load DL1:1:",
                   "load DL1:0:crane,crane,crane,crane,crane,crane", "share",
                   "load DL1:42:-", "share", "quit"))
assert checkpoint[2][-1] == "DL1:1:-" and checkpoint[4][-1] == "DL1:1:amber", checkpoint
assert checkpoint[5][-1] == "Share: Daily Lexicon day=1 playing 1/6 =...~", checkpoint
assert checkpoint[7][-1] == "DL1:1:amber,apart", checkpoint
assert checkpoint[9][:-1] == checkpoint[4][:-1] and checkpoint[9][-1] == "LOADED DL1", checkpoint
assert checkpoint[10][:-1] == checkpoint[7][:-1] and checkpoint[10][-1] == "LOADED DL1", checkpoint
assert all(f[:-1] == checkpoint[10][:-1] and f[-1] == "ERROR invalid DL1 checkpoint"
           for f in checkpoint[11:16]), checkpoint
assert checkpoint[16][0] == "DAILY LEXICON day=0 lost remaining=0", checkpoint
assert checkpoint[17][-1].startswith("Share: Daily Lexicon day=0 lost 6/6 "), checkpoint
assert "amber" not in checkpoint[17][-1] and "crane" not in checkpoint[17][-1], checkpoint
assert checkpoint[18][0] == "DAILY LEXICON day=42 playing remaining=6", checkpoint
assert checkpoint[19][-1] == "Share: Daily Lexicon day=42 playing 0/6", checkpoint

launcher = Path(__file__).with_name("run.py")
before = int(time.time()) // 86400
run = subprocess.run([sys.executable, str(launcher), "--binary", str(native)],
                     input="quit\n", check=True, capture_output=True, text=True, timeout=20)
after = int(time.time()) // 86400
assert any(f"DAILY LEXICON day={day} playing remaining=6" in run.stdout.splitlines()
           for day in (before, after)) and "BYE daily-lexicon" in run.stdout, run.stdout
chosen = subprocess.run([sys.executable, str(launcher), "--binary", str(native), "--day", "1"],
                        input="quit\n", check=True, capture_output=True, text=True, timeout=20)
assert "DAILY LEXICON day=1 playing remaining=6" in chosen.stdout.splitlines(), chosen.stdout
print("ID_DAILY_LEXICON_NATIVE_OK")
print("ID_DAILY_LEXICON_CHECKPOINT_OK")

letters = play(("day 0", "letters", "allee", "letters", "crane", "letters", "save",
                "day 1", "letters", "load DL1:0:allee,crane", "letters", "share", "quit"))
blank = "LETTERS exact=- misplaced=- absent=- untried=abcdefghijklmnopqrstuvwxyz"
assert letters[2][-1] == letters[9][-1] == blank and letters[2][:-1] == letters[1][:-1], letters
assert letters[4][-1].startswith("LETTERS exact=ae misplaced=- absent=l untried="), letters
assert letters[4][:-1] == letters[3][:-1], letters
assert letters[6][-1] == "LETTERS exact=ae misplaced=r absent=cln untried=bdfghijkmopqstuvwxyz", letters
assert letters[6][:-1] == letters[5][:-1] and letters[7][-1] == "DL1:0:allee,crane", letters
assert letters[11] == letters[6] and letters[12][-1].startswith("Share: Daily Lexicon day=0 playing 2/6"), letters
assert "amber" not in "\n".join(letters[6]) and "amber" not in letters[12][-1], letters
print("ID_DAILY_LEXICON_LETTERS_OK")
