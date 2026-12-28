"""Play each Clockwork Courier route through its native text interface."""
# Subprocess stdin/stdout smoke harness for the native `roc-stdio` binary;
# invokes no `roc_init`/`roc_update`/`roc_view` callbacks or Wasm32 guest ABI
# exports directly (see `../roc-stdio/platform.roc`, `../roc-stdio/README.md`,
# and `../roc-world/ABI.md`).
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

def transcript(values):
    output = subprocess.run([str(exe)], input="\n".join(values) + "\n",
                            text=True, capture_output=True, check=True, timeout=20)
    return [frame.splitlines() for frame in re.split(r"(?m)(?=^COURIER )", output.stdout)
            if frame.startswith("COURIER ")]

source = transcript(("sluice", "e", "pulse", "e", "checkpoint", "quit"))
token = source[5][-1]
assert token == "CC1|sluice|e,pulse,e", source
restored = transcript(("load|" + token, "dash e", "e", "e", "checkpoint",
                       "load|CC2|sluice|e", "load|CC1|causeway|dash w",
                       "load|CC1|causeway|" + ",".join(["wait"] * 201),
                       "load|CC1|causeway|" + "x" * 1500, "load|CC1|viaduct|-",
                       "checkpoint", "quit"))
assert restored[1][:-1] == source[5][:-1] and restored[1][-1] == "CHECKPOINT restored", restored
assert restored[4][-1] == "DELIVERED", restored
victory = restored[5][-1]
for candidate in restored[6:10]:
    assert candidate[:-1] == restored[5][:-1] and candidate[-1].startswith("Invalid checkpoint"), candidate
assert restored[11][-1] == "CC1|viaduct|-", restored
victory_restore = transcript(("load|" + victory, "undo", "e", "quit"))
assert victory_restore[1][:-1] == restored[5][:-1] and victory_restore[3][-1] == "DELIVERED", victory_restore
print("ID_CLOCKWORK_COURIER_CHECKPOINT_OK")

causeway_win = ("e", "dash e", "wait", "wait", "dash e", "e", "e")
sluice_win = ("e", "pulse", "e", "dash e", "e", "e")
score_run = transcript(("scores", "wait", *causeway_win, "scores", "restart",
                        *causeway_win, "scores", "restart", "wait", *causeway_win, "scores",
                        "sluice", *sluice_win, "scores", "undo", "scores",
                        "load|" + victory, "scores", "viaduct", "scores", "quit"))
scores = [f[-1] for f in score_run if f[-1].startswith("SCORES ")]
assert scores == ["SCORES causeway=- sluice=- viaduct=-",
                  "SCORES causeway=8 sluice=- viaduct=-",
                  "SCORES causeway=7 sluice=- viaduct=-",
                  "SCORES causeway=7 sluice=- viaduct=-",
                  *("SCORES causeway=7 sluice=6 viaduct=-",) * 4], scores
fresh_scores = transcript(("load|" + victory, "scores", "quit"))
assert fresh_scores[2][-1] == "SCORES causeway=- sluice=- viaduct=-", fresh_scores
print("ID_CLOCKWORK_COURIER_SCORES_OK")

previews = transcript(("moves", "e", "moves", "dash e", "moves", "sluice", "e", "moves",
                       "pulse", "moves", "load|" + victory, "moves", "quit"))
expected = {1: "MOVES e, pulse, wait", 3: "MOVES w, dash e, pulse, wait",
            5: "MOVES pulse, wait", 8: "MOVES w, pulse, wait",
            10: "MOVES e, w, wait", 12: "MOVES none"}
for frame, message in expected.items():
    assert previews[frame][:-1] == previews[frame - 1][:-1], previews
    assert previews[frame][-1] == message, previews
limit = transcript((*("wait",) * 200, "moves", "quit"))
assert limit[201][:-1] == limit[200][:-1] and limit[201][-1] == "MOVES none", limit
print("ID_CLOCKWORK_COURIER_MOVES_OK")
