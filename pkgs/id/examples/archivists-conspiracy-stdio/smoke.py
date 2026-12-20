"""Play the first mystery end to end through the native text interface."""
from pathlib import Path
import re
import subprocess
import sys

native = Path(sys.argv[1]).resolve(strict=True)
commands = (
    "help", "clues", "read watch", "read register", "read ribbon", "read key",
    "read unknown", "options", "submit", "set mara gallery note", "set orin loft key",
    "set rhea loft ribbon", "set rhea dock ribbon", "submit", "clear orin", "set mara loft note",
    "set orin gallery key", "submit", "clear rhea", "restart", "quit",
)
run = subprocess.run(
    [str(native)], input="\n".join(commands) + "\n",
    check=True, capture_output=True, text=True, timeout=20,
)
frames = [part.splitlines() for part in re.split(r"(?m)(?=^ARCHIVIST )", run.stdout)
          if part.startswith("ARCHIVIST ")]
assert len(frames) == len(commands) + 1 and all(len(f) == 3 for f in frames), frames
assert frames[0][:2] == ["ARCHIVIST investigating", "mara=- orin=- rhea=-"], frames
assert frames[2][-1] == "CLUES watch register ribbon key", frames
assert all(word in frames[i][-1] for i, word in [(3, "loft"), (4, "dock"), (5, "ribbon"), (6, "key")]), frames
assert frames[7][-1] == "ERROR unknown clue" and "gallery" in frames[8][-1], frames
assert frames[9][-1].startswith("Assign each person"), frames
assert frames[12][:-1] == frames[11][:-1] and "already assigned" in frames[12][-1], frames
assert frames[14][-1] == "CONTRADICTION watch; read that clue again.", frames
assert frames[18][:2] == ["ARCHIVIST solved", "mara=loft/note orin=gallery/key rhea=dock/ribbon"], frames
assert frames[19][:-1] == frames[18][:-1] and frames[19][-1].startswith("Case closed"), frames
assert frames[20] == frames[0] and frames[21][-1] == "BYE archivists-conspiracy", frames
print("ID_ARCHIVISTS_NATIVE_CASE_OK")
