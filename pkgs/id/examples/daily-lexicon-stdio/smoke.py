"""Exercise marked guesses, daily selection and terminal outcomes."""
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
