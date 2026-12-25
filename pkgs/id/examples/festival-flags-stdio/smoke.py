"""Exercise each Festival Flags round through the native terminal interface."""
# Subprocess stdin/stdout smoke harness for the native `roc-stdio` binary;
# invokes no `roc_init`/`roc_update`/`roc_view` callbacks or Wasm32 guest ABI
# exports directly (see `../roc-stdio/platform.roc`, `../roc-stdio/README.md`,
# and `../roc-world/ABI.md`).
from pathlib import Path
import re
import subprocess
import sys

exe = Path(sys.argv[1]).resolve(strict=True)
commands = ("1213", "12é", "1122", "6666", "orchard", "4356", "summit",
            *("6666",) * 10, "restart", "quit")
result = subprocess.run([str(exe)], input="\n".join(commands) + "\n",
                        capture_output=True, text=True, check=True, timeout=20)
frames = [frame.splitlines() for frame in re.split(r"(?m)(?=^FESTIVAL )", result.stdout)
          if frame.startswith("FESTIVAL ")]
assert len(frames) == len(commands) + 1, frames
assert frames[0][1] == "Playing | Remaining 10", frames
assert frames[1][1:3] == ["Playing | Remaining 9", "1213: exact 1, misplaced 2"], frames
assert frames[2][:-1] == frames[1][:-1] and "four digits" in frames[2][-1], frames
assert all(not any(line.startswith("Flags were ") for line in f) for f in frames[:3]), frames
assert frames[3][1] == "Won | Remaining 8" and "Flags were 1122" in frames[3], frames
assert frames[4][:-1] == frames[3][:-1] and frames[4][-1].startswith("Round finished"), frames
assert frames[5][:2] == ["FESTIVAL orchard", "Playing | Remaining 10"], frames
assert frames[6][1] == "Won | Remaining 9", frames
assert frames[17][:2] == ["FESTIVAL summit", "Lost | Remaining 0"], frames
assert "Flags were 5251" in frames[17], frames
assert frames[18][:2] == ["FESTIVAL summit", "Playing | Remaining 10"], frames
assert frames[19][-1] == "BYE festival-flags", frames
print("ID_FESTIVAL_FLAGS_NATIVE_OK")

hint_commands = ("hint", "1213", "hint", "hint", "1122", "hint", "summit", "hint", "quit")
hint_result = subprocess.run([str(exe)], input="\n".join(hint_commands) + "\n",
                             capture_output=True, text=True, check=True, timeout=20)
hints = [frame.splitlines() for frame in re.split(r"(?m)(?=^FESTIVAL )", hint_result.stdout)
         if frame.startswith("FESTIVAL ")]
assert len(hints) == len(hint_commands) + 1, hints
assert hints[1][:-1] == hints[0][:-1], hints
assert hints[1][-1] == "Try 1111: consistent with the clues so far.", hints
assert hints[3][:-1] == hints[2][:-1] and hints[4] == hints[3], hints
guess = re.fullmatch(r"Try ([1-6]{4}): consistent with the clues so far\.", hints[3][-1])
assert guess is not None, hints
candidate, prior = guess.group(1), "1213"
exact = sum(a == b for a, b in zip(candidate, prior))
overlap = sum(min(candidate.count(digit), prior.count(digit)) for digit in "123456")
assert (exact, overlap - exact) == (1, 2), hints
assert hints[6][:-1] == hints[5][:-1] and hints[6][-1] == "Hints are only available during a round.", hints
assert hints[8][-1] == hints[1][-1], hints
print("ID_FESTIVAL_FLAGS_HINT_OK")

def replay_transcript(inputs):
    r = subprocess.run([str(exe)], input="\n".join(inputs) + "\n",
                       capture_output=True, text=True, check=True, timeout=20)
    return [frame.splitlines() for frame in re.split(r"(?m)(?=^FESTIVAL )", r.stdout)
            if frame.startswith("FESTIVAL ")]

live = replay_transcript(("1213", "hint", "checkpoint", "quit"))
token = live[3][-1]
assert token == "FF1|harbor|1213", live
saved = replay_transcript(("orchard", "load|" + token, "hint", "load|FF0|harbor|1213",
                          "load|FF1|harbor|1217", "load|FF1|harbor|1122,1111",
                          "load|FF1|harbor|" + ",".join(["6666"] * 11),
                          "load|FF1|harbor|" + "x" * 96,
                          "1122", "checkpoint", "load|FF1|summit|-", "quit"))
assert saved[2][:-1] == live[3][:-1] and saved[2][-1] == "CHECKPOINT restored", saved
assert saved[3][-1] == live[2][-1], saved
for frame in saved[4:9]:
    assert frame[:-1] == saved[2][:-1] and frame[-1].startswith("Invalid checkpoint"), frame
assert saved[9][1] == "Won | Remaining 8", saved
assert saved[10][-1] == "FF1|harbor|1213,1122", saved
assert saved[11][:2] == ["FESTIVAL summit", "Playing | Remaining 10"], saved
won = replay_transcript(("load|" + saved[10][-1], "quit"))
assert won[1][:-1] == saved[9][:-1], won
print("ID_FESTIVAL_FLAGS_CHECKPOINT_OK")

record_frames = replay_transcript(("records", "1213", "1122", "records", "restart", "1122",
                                   "records", "orchard", "hint", "4356", "records", "restart",
                                   "4356", "records", "load|FF1|summit|-", "5251", "records",
                                   "restart", "5251", "records", "quit"))
records = [f[-1] for f in record_frames if f[-1].startswith("RECORDS ")]
assert records == ["RECORDS harbor=- orchard=- summit=- unassisted",
                   "RECORDS harbor=2 orchard=- summit=- unassisted",
                   "RECORDS harbor=1 orchard=- summit=- unassisted",
                   "RECORDS harbor=1 orchard=- summit=- practice",
                   "RECORDS harbor=1 orchard=1 summit=- unassisted",
                   "RECORDS harbor=1 orchard=1 summit=- practice",
                   "RECORDS harbor=1 orchard=1 summit=1 unassisted"], records
print("ID_FESTIVAL_FLAGS_RECORDS_OK")

names = replay_transcript(("palette", "red  gold red green", "red orange red green",
                           "checkpoint", "red red gold gold", "records", "quit"))
assert names[1][:-1] == names[0][:-1] and names[1][-1].startswith("PALETTE 1 red"), names
assert names[2][1:3] == live[1][1:3], (names, live)
assert names[3][:-1] == names[2][:-1] and "four names" in names[3][-1], names
assert names[4][-1] == "FF1|harbor|1213", names
assert names[5][1] == "Won | Remaining 8", names
assert names[6][-1] == "RECORDS harbor=2 orchard=- summit=- unassisted", names
print("ID_FESTIVAL_FLAGS_PALETTE_OK")
