"""Check turn, board rendering, refusals and restart in the native player."""

from pathlib import Path
import re
import subprocess
import sys

commands = ("drop 0 nope", "drop 9 spawn", "drop 0 spawn", "restart", "quit")
native = Path(sys.argv[1]).resolve(strict=True)
result = subprocess.run(
    [str(native)], input="\n".join(commands) + "\n", check=True,
    capture_output=True, text=True, timeout=20,
)
frames = [part.splitlines() for part in
          re.split(r"(?m)(?=^TETROMINO piece=)", result.stdout)
          if part.startswith("TETROMINO piece=")]
assert len(frames) == 6, frames
fresh, bad_facing, bad_place, locked, restarted, bye = frames
assert all(len(frame) == 22 for frame in frames), frames
assert fresh[0].startswith("TETROMINO piece=") and fresh[0].endswith(" playing"), fresh
assert fresh[1:21] == [".........."] * 20, fresh
assert bad_facing[:-1] == bad_place[:-1] == fresh[:-1], frames
assert bad_facing[-1] == "ERROR invalid drop syntax", bad_facing
assert bad_place[-1] == "ERROR invalid placement", bad_place
assert sum(row.count("#") for row in locked[1:21]) == 4, locked
assert locked[-1].startswith("LOCK row=") and locked[-1].endswith(" cleared=0"), locked
assert restarted[:-1] == fresh[:-1] and restarted[-1] == "RESTARTED", restarted
assert bye[:-1] == fresh[:-1] and bye[-1] == "BYE tetromino", bye
print("ID_TETROMINO_STDIO_OK")

checkpoint_moves = ("save", "drop 0 spawn", "save", "quit")
saved_run = subprocess.run(
    [str(native)], input="\n".join(checkpoint_moves) + "\n", check=True,
    capture_output=True, text=True, timeout=20,
)
saves = [line.removeprefix("SAVE ") for line in saved_run.stdout.splitlines()
         if line.startswith("SAVE ")]
assert len(saves) == 2 and saves[0].endswith(":-") and saves[1].endswith(":0s"), saves

loaded = subprocess.run(
    [str(native)], input=f"load {saves[1]}\nload TET1:0:9s\nload TET1:18446744073709551616:-\nsave\nquit\n",
    check=True, capture_output=True, text=True, timeout=20,
)
after = [part.splitlines() for part in
         re.split(r"(?m)(?=^TETROMINO piece=)", loaded.stdout)
         if part.startswith("TETROMINO piece=")]
assert len(after) == 6, after
assert after[1][:-1] == locked[:-1] and after[1][-1] == "RESTORED", after
assert after[2][:-1] == after[3][:-1] == after[1][:-1], after
assert after[2][-1] == "ERROR checkpoint replay refused", after
assert after[3][-1] == "ERROR invalid checkpoint", after
assert after[4][-1] == f"SAVE {saves[1]}", after
print("ID_TETROMINO_NATIVE_SAVE_OK")
