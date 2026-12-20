"""Play each Clockwork Courier route through its native text interface."""
from pathlib import Path
import re
import subprocess
import sys

exe = Path(sys.argv[1]).resolve(strict=True)
commands = ("e", "e", "dash e", "dash e", "wait", "wait", "dash e", "e", "e",
            "sluice", "e", "dash e", "pulse", "e", "dash e", "e", "e",
            "viaduct", "dash e", "pulse", "e", "e", "e", "e", "e", "quit")
run = subprocess.run([str(exe)], input="\n".join(commands) + "\n",
                     text=True, capture_output=True, check=True, timeout=20)
frames = [part.splitlines() for part in re.split(r"(?m)(?=^COURIER )", run.stdout)
          if part.startswith("COURIER ")]
assert len(frames) == len(commands) + 1 and all(len(f) == 4 for f in frames), frames
assert frames[2][:-1] == frames[1][:-1] and frames[2][-1].startswith("BLOCKED"), frames
assert frames[4][:-1] == frames[3][:-1] and frames[4][-1] == "Dash is recharging.", frames
assert frames[9][-1] == "DELIVERED" and frames[9][0] == "COURIER causeway turns=7", frames
assert frames[12][:-1] == frames[11][:-1] and frames[12][-1].startswith("BLOCKED"), frames
assert frames[13][2].startswith("dash=ready pulse=3 gate=2"), frames
assert frames[17][-1] == "DELIVERED" and frames[17][0] == "COURIER sluice turns=6", frames
assert frames[25][-1] == "DELIVERED" and frames[25][0] == "COURIER viaduct turns=7", frames
assert frames[26][-1] == "BYE clockwork-courier", frames
undo_commands = ("undo", "e", "e", "dash e", "dash e", "undo", "dash e",
                 "wait", "wait", "dash e", "e", "e", "undo", "e", "viaduct", "undo", "quit")
undo_run = subprocess.run([str(exe)], input="\n".join(undo_commands) + "\n",
                          text=True, capture_output=True, check=True, timeout=20)
undo_frames = [part.splitlines() for part in re.split(r"(?m)(?=^COURIER )", undo_run.stdout)
               if part.startswith("COURIER ")]
assert len(undo_frames) == len(undo_commands) + 1, undo_frames
assert undo_frames[1][-1] == "Nothing to undo.", undo_frames
assert undo_frames[6][:-1] == undo_frames[2][:-1] and undo_frames[6][-1] == "UNDONE", undo_frames
assert undo_frames[7][:-1] == undo_frames[4][:-1], undo_frames
assert undo_frames[12][-1] == "DELIVERED", undo_frames
assert undo_frames[13][:-1] == undo_frames[11][:-1] and undo_frames[13][-1] == "UNDONE", undo_frames
assert undo_frames[14][:-1] == undo_frames[12][:-1] and undo_frames[14][-1] == "DELIVERED", undo_frames
assert undo_frames[16][0] == "COURIER viaduct turns=0" and undo_frames[16][-1] == "Nothing to undo.", undo_frames
print("ID_CLOCKWORK_COURIER_UNDO_OK")
print("ID_CLOCKWORK_COURIER_NATIVE_OK")
