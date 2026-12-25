"""Run the real native host through both boards."""
# Native stdio smoke test for `main.roc`/`build.sh` on `../roc-stdio/platform.roc`;
# invokes no Wasm guest ABI exports (see `../roc-world/ABI.md` for Wasm32 ABI v1).
from pathlib import Path
import re
import subprocess
import sys

binary = Path(sys.argv[1]).resolve(strict=True)
commands = ("north", "east", "east", "wait", "restart", "south", "south",
            "wait", "tutorial", "east", "restart", "chase", "quit")
def play(commands):
    run = subprocess.run([str(binary)], input="\n".join(commands) + "\n",
                     text=True, check=True, capture_output=True, timeout=20)
    frames = [block.splitlines() for block in re.split(r"(?m)(?=^CHOMPER MAZE )", run.stdout)
              if block.startswith("CHOMPER MAZE ")]
    assert len(frames) == len(commands) + 1 and all(len(frame) == 9 for frame in frames), frames
    return frames

frames = play(commands)
assert frames[0][0] == "CHOMPER MAZE chase playing score=0 power=0 pellets=17", frames
assert frames[0][2] == "#P...G#" and frames[0][4] == "#o....#", frames
assert frames[1][:-1] == frames[0][:-1] and frames[1][-1] == "BLOCKED: no turn used", frames
assert frames[2][0] == "CHOMPER MAZE chase playing score=10 power=0 pellets=16", frames
assert frames[3][0] == "CHOMPER MAZE chase lost score=20 power=0 pellets=15" and "X" in frames[3][2], frames
assert frames[3][-1] == "CAUGHT" and frames[4][:-1] == frames[3][:-1], frames
assert frames[5] == frames[0] and frames[6][0].endswith("score=10 power=0 pellets=16"), frames
assert frames[7][0].endswith("score=60 power=3 pellets=15"), frames
assert frames[8][0].endswith("score=60 power=2 pellets=15"), frames
assert frames[9][0] == "CHOMPER MAZE tutorial playing score=0 power=0 pellets=1", frames
assert frames[10][0] == "CHOMPER MAZE tutorial won score=10 power=0 pellets=0", frames
assert frames[10][-1] == "CLEARED" and frames[11] == frames[9] and frames[12] == frames[0], frames
assert frames[13][-1] == "BYE chomper-maze", frames
print("ID_CHOMPER_MAZE_NATIVE_OK")

replay = play(("undo", "north", "save", "south", "south", "wait", "save",
               "undo", "tutorial", "load CM1:chase:s,s,.", "load CM1:chase:n",
               "load CM1:chase:", "load CM1:chase:s,s,x", "load CM1:tutorial:e,e",
               "load CM2:chase:s,s,.", "load CM1:chase:" + ",".join(["."] * 513),
               "load CM1:chase:e,e", "undo", "east", "tutorial", "east",
               "save", "restart", "load CM1:tutorial:e", "undo", "quit"))
assert replay[1][-1] == "No turn to undo." and replay[3][-1] == "CM1:chase:-", replay
assert replay[7][-1] == "CM1:chase:s,s,." and replay[8][:-1] == replay[5][:-1], replay
assert replay[10][:-1] == replay[7][:-1] and replay[10][-1] == "LOADED CM1", replay
assert all(f[:-1] == replay[10][:-1] and f[-1] == "ERROR invalid CM1 checkpoint"
           for f in replay[11:17]), replay
assert replay[17][:-1] == frames[3][:-1] and replay[18][:-1] == frames[2][:-1], replay
assert replay[19] == frames[3], replay
assert replay[22][-1] == "CM1:tutorial:e" and replay[24][:-1] == frames[10][:-1], replay
assert replay[25][:-1] == frames[9][:-1] and replay[25][-1] == "UNDONE", replay
print("ID_CHOMPER_MAZE_CHECKPOINT_OK")

preview = play(("moves", "save", "east", "moves", "save", "east", "moves",
                "tutorial", "moves", "east", "moves", "save", "quit"))
assert preview[1][:-1] == preview[0][:-1] and preview[2][-1] == "CM1:chase:-", preview
assert preview[1][-1] == "MOVES n=blocked e=safe s=safe w=blocked wait=safe", preview
assert preview[4][:-1] == preview[3][:-1] and "e=caught" in preview[4][-1], preview
assert preview[5][-1] == "CM1:chase:e" and preview[6][-1] == "CAUGHT", preview
assert preview[7][-1] == "Round finished. Type restart or pick a board.", preview
assert preview[9][:-1] == preview[8][:-1] and "e=clears" in preview[9][-1], preview
assert preview[10][-1] == "CLEARED" and preview[12][-1] == "CM1:tutorial:e", preview
print("ID_CHOMPER_MAZE_MOVE_PREVIEW_OK")

drill = play(("boards", "power", "east", "east", "east", "east", "save",
              "restart", "load CM1:power:e,e,e,e", "undo", "east", "tutorial", "quit"))
assert drill[1][:-1] == drill[0][:-1] and "power: practice" in drill[1][-1], drill
assert drill[2][0] == "CHOMPER MAZE power playing score=0 power=0 pellets=3", drill
assert drill[3][0].endswith("score=50 power=3 pellets=2"), drill
assert drill[5][0].endswith("score=260 power=1 pellets=1"), drill
assert drill[6][0] == "CHOMPER MAZE power won score=270 power=0 pellets=0", drill
assert drill[7][-1] == "CM1:power:e,e,e,e" and drill[8] == drill[2], drill
assert drill[9][:-1] == drill[6][:-1] and drill[9][-1] == "LOADED CM1", drill
assert drill[10][:-1] == drill[5][:-1] and drill[11] == drill[6], drill
assert drill[12][0].startswith("CHOMPER MAZE tutorial playing"), drill
print("ID_CHOMPER_MAZE_POWER_DRILL_OK")

records = play(("records", "record CM1:tutorial:.,e", "records", "record CM1:tutorial:e",
                "record CM1:tutorial:.,e", "records", "record CM1:chase:e,e",
                "record CM1:power:e,e", "record CM1:tutorial:w", "power",
                "east", "east", "east", "east", "records", "undo",
                "load CM1:tutorial:-", "restart", "records", "quit"))
assert records[1][-1] == "BEST points/turns tutorial=- power=- chase=-", records
assert records[2][:-1] == records[1][:-1] and records[2][-1] == "RECORDED CM1 CLEAR", records
assert records[3][-1].endswith("tutorial=10/2 power=- chase=-"), records
assert records[6][-1].endswith("tutorial=10/1 power=- chase=-"), records
assert records[7][-1] == "Not a cleared round." and records[8][-1] == "Not a cleared round.", records
assert records[9][-1] == "ERROR invalid CM1 checkpoint", records
assert records[14][-1] == "CLEARED", records
assert records[15][-1].endswith("tutorial=10/1 power=270/4 chase=-"), records
assert records[19][-1] == records[15][-1] and records[19][0].startswith("CHOMPER MAZE tutorial playing"), records
print("ID_CHOMPER_MAZE_RECORDS_OK")

audit = play(("south", "save", "audit CM1:power:e,e,e,e", "audit CM1:power:e,e,e,e 0",
              "audit CM1:power:e,e,e,e 1", "audit CM1:chase:e,e", "audit CM1:tutorial:e,e 0",
              "audit CM1:power:e,e,e,e 5", "audit CM1:power:e,e,e,e 01", "save", "records", "quit"))
assert audit[3][-1].startswith("AUDIT power turn=4/4 won score=270 power=0 pellets=0 "), audit
assert audit[4][-1] == "AUDIT power turn=0/4 playing score=0 power=0 pellets=3 player=8 ghost=10", audit
assert audit[5][-1].startswith("AUDIT power turn=1/4 playing score=50 power=3 pellets=2 "), audit
assert audit[6][-1].startswith("AUDIT chase turn=2/2 lost score=20 power=0 pellets=15 "), audit
assert audit[7][-1] == "ERROR invalid CM1 checkpoint", audit
assert audit[8][-1] == "ERROR turn exceeds checkpoint length" and "ERROR expected" in audit[9][-1], audit
assert all(f[:-1] == audit[1][:-1] for f in audit[2:12]), audit
assert audit[2][-1] == audit[10][-1] == "CM1:chase:s", audit
assert audit[11][-1] == "BEST points/turns tutorial=- power=- chase=-", audit
print("ID_CHOMPER_MAZE_AUDIT_OK")

held = play(("tutorial", "press key e", "press touch e", "press pad w", "step",
             "release key e", "step", "release pad w", "press pad n", "step", "save",
             "cancel pad", "step", "save", "undo", "step", "restart", "step",
             "press touch e", "load CM1:tutorial:-", "step", "quit"))
assert held[5][-1] == held[7][-1] == "No direction held.", held
assert held[10][-1] == "Diagonal held: choose one direction.", held
assert held[11][-1] == "CM1:tutorial:-", held
assert held[13][-1] == "CLEARED" and held[14][-1] == "CM1:tutorial:e", held
assert held[15][-1] == "UNDONE" and held[16][-1] == "No direction held.", held
assert held[18][-1] == "No direction held." and held[21][-1] == "No direction held.", held
print("ID_CHOMPER_MAZE_HELD_INPUT_OK")

finger = play(("tutorial", "contact 1 e", "contact 2 e", "lift 1", "contact 2 w",
               "press key e", "step", "contact 2 e", "lift 4294967296", "step", "save",
               "undo", "step", "contact 3 e", "press touch w", "lift 3", "step", "save",
               "blur", "step", "quit"))
assert finger[7][-1] == "No direction held.", finger
assert finger[9][-1] == "ERROR invalid contact ID", finger
assert finger[10][-1] == "CLEARED" and finger[11][-1] == "CM1:tutorial:e", finger
assert finger[12][-1] == "UNDONE" and finger[13][-1] == "No direction held.", finger
assert finger[16][-1] == "No tracked contacts.", finger
assert finger[17][-1] == "BLOCKED: no turn used" and finger[18][-1] == "CM1:tutorial:-", finger
assert finger[20][-1] == "No direction held.", finger
print("ID_CHOMPER_MAZE_TOUCH_CONTACTS_OK")
