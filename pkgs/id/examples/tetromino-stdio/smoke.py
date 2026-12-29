"""Check turn, board rendering, refusals and restart in the native player."""
# Native stdio smoke test for `main.roc`/`build.sh` on `../roc-stdio/platform.roc`;
# invokes no Wasm guest ABI exports (see `../roc-world/ABI.md` for Wasm32 ABI v1).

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

preview_commands = ("save", "preview 0 spawn", "save", "preview 9 spawn", "hide", "preview 0 spawn", "drop 0 spawn", "quit")
preview_run = subprocess.run(
    [str(native)], input="\n".join(preview_commands) + "\n", check=True,
    capture_output=True, text=True, timeout=20,
)
preview_frames = [part.splitlines() for part in
                  re.split(r"(?m)(?=^TETROMINO piece=)", preview_run.stdout)
                  if part.startswith("TETROMINO piece=")]
assert len(preview_frames) == len(preview_commands) + 1, preview_frames
start, before_save, ghost, during_save, rejected, hidden, shown_again, committed, exiting = preview_frames
assert ghost[0] == start[0] and ghost[-1].startswith("PREVIEW row="), ghost
assert sum(row.count("o") for row in ghost[1:21]) == 4, ghost
assert all("#" not in row for row in ghost[1:21]), ghost
assert before_save[-1] == during_save[-1] and before_save[-1].startswith("SAVE TET1:"), preview_frames
assert rejected[:-1] == ghost[:-1] and rejected[-1] == "ERROR invalid placement", rejected
assert hidden[:-1] == start[:-1] and shown_again[:-1] == ghost[:-1], preview_frames
assert committed[:-1] == locked[:-1], committed
assert committed[1:21] == [row.replace("o", "#") for row in ghost[1:21]], committed
assert exiting[-1] == "BYE tetromino", exiting
print("ID_TETROMINO_GHOST_OK")

score_commands = ("score", "drop 0 spawn", "save", "score", "restart", "score", "quit")
score_run = subprocess.run(
    [str(native)], input="\n".join(score_commands) + "\n", check=True,
    capture_output=True, text=True, timeout=20,
)
scan = [part.splitlines() for part in
        re.split(r"(?m)(?=^TETROMINO piece=)", score_run.stdout)
        if part.startswith("TETROMINO piece=")]
assert len(scan) == len(score_commands) + 1, scan
assert scan[1][-1] == scan[6][-1] == "SCORE points=0 lines=0 turns=0", scan
distance = int(re.fullmatch(r"LOCK row=(\d+) cleared=0", scan[2][-1]).group(1))
assert scan[4][-1] == f"SCORE points={distance * 2} lines=0 turns=1", scan
assert scan[4][:-1] == scan[2][:-1], scan
token = scan[3][-1].removeprefix("SAVE ")
replay_score = subprocess.run(
    [str(native)], input=f"load {token}\nscore\nquit\n", check=True,
    capture_output=True, text=True, timeout=20,
)
assert scan[4][-1] in replay_score.stdout.splitlines(), replay_score.stdout
print("ID_TETROMINO_NATIVE_SCORE_OK")

next_commands = ("save", "next", "next", "save", "drop 0 spawn", "next", "save",
                 "load " + saves[1], "next", "restart", "next", "quit")
next_run = subprocess.run(
    [str(native)], input="\n".join(next_commands) + "\n", check=True,
    capture_output=True, text=True, timeout=20,
)
look = [part.splitlines() for part in
        re.split(r"(?m)(?=^TETROMINO piece=)", next_run.stdout)
        if part.startswith("TETROMINO piece=")]
assert len(look) == len(next_commands) + 1, look
assert look[1][-1] == look[4][-1] == "SAVE " + saves[0], look
before = re.fullmatch(r"NEXT ([IJLOSTZ]) ([IJLOSTZ]) ([IJLOSTZ])", look[2][-1])
later = re.fullmatch(r"NEXT ([IJLOSTZ]) ([IJLOSTZ]) ([IJLOSTZ])", look[6][-1])
assert before and later and before.groups()[1:] == later.groups()[:2], look
assert look[5][0].split()[1] == "piece=" + before[1], look
assert look[2] == look[3] == look[11] and look[2][:-1] == look[0][:-1], look
assert look[7][-1] == "SAVE " + saves[1] and look[6] == look[9], look
assert look[12][-1] == "BYE tetromino", look
print("ID_TETROMINO_NATIVE_NEXT_OK")

undo_commands = ("undo", "drop 0 spawn", "next", "save", "drop 0 spawn",
                 "save", "undo", "next", "save", "score", "undo", "save", "undo", "quit")
undo_run = subprocess.run(
    [str(native)], input="\n".join(undo_commands) + "\n", check=True,
    capture_output=True, text=True, timeout=20,
)
undo_frames = [part.splitlines() for part in
               re.split(r"(?m)(?=^TETROMINO piece=)", undo_run.stdout)
               if part.startswith("TETROMINO piece=")]
assert len(undo_frames) == len(undo_commands) + 1, undo_frames
assert undo_frames[1][:-1] == fresh[:-1] and undo_frames[1][-1] == "No accepted drop to undo.", undo_frames
assert undo_frames[2] == locked and undo_frames[5][-1].startswith("LOCK "), undo_frames
assert undo_frames[4][-1] == undo_frames[9][-1] == "SAVE " + saves[1], undo_frames
assert undo_frames[6][-1] == "SAVE " + saves[1] + ",0s", undo_frames
assert undo_frames[7][:-1] == locked[:-1] and undo_frames[7][-1] == "UNDID last drop.", undo_frames
assert undo_frames[3] == undo_frames[8] and undo_frames[10][-1] == scan[4][-1], undo_frames
assert undo_frames[11][:-1] == fresh[:-1] and undo_frames[11][-1] == "UNDID last drop.", undo_frames
assert undo_frames[12][-1] == "SAVE " + saves[0] and undo_frames[13] == undo_frames[1], undo_frames
token = undo_frames[6][-1].removeprefix("SAVE ")
loaded_undo = subprocess.run(
    [str(native)], input=f"load {token}\nundo\nnext\nsave\nquit\n",
    check=True, capture_output=True, text=True, timeout=20,
)
loaded_frames = [part.splitlines() for part in
                 re.split(r"(?m)(?=^TETROMINO piece=)", loaded_undo.stdout)
                 if part.startswith("TETROMINO piece=")]
assert len(loaded_frames) == 6 and loaded_frames[1][-1] == "RESTORED", loaded_frames
assert loaded_frames[2:5] == undo_frames[7:10], loaded_frames
print("ID_TETROMINO_NATIVE_UNDO_OK")

def challenge_play(commands):
    run = subprocess.run([str(native)], input="\n".join(commands) + "\n",
                         check=True, capture_output=True, text=True, timeout=20)
    return [part.splitlines() for part in
            re.split(r"(?m)(?=^TETROMINO piece=)", run.stdout)
            if part.startswith("TETROMINO piece=")]

seeded = challenge_play(("challenge 42", "next", "seed", "drop 0 spawn", "save",
                         "challenge 042", "challenge 18446744073709551616", "save",
                         "restart", "next", "challenge 18446744073709551615", "seed",
                         "challenge 42", "next", "score", "undo", "quit"))
same = challenge_play(("challenge 42", "next", "drop 0 spawn", "save", "quit"))
assert seeded[1][-1] == "STARTED challenge 42" and seeded[3][-1] == "CHALLENGE 42", seeded
assert seeded[2] == same[2] == seeded[10] == seeded[14] and seeded[4] == same[3], seeded
assert seeded[5] == same[4] == seeded[8] and seeded[5][-1] == "SAVE TET1:42:0s", seeded
assert all(f[:-1] == seeded[4][:-1] and f[-1].startswith("ERROR expected") for f in seeded[6:8]), seeded
assert all("#" not in row for row in seeded[13][1:21]), seeded
assert seeded[12][-1] == "CHALLENGE 18446744073709551615" and seeded[15][-1] == "SCORE points=0 lines=0 turns=0", seeded
assert seeded[16][-1] == "No accepted drop to undo.", seeded
print("ID_TETROMINO_CHALLENGE_OK")

token = "TET1:0:0s,2s,5s,7b"
explained = challenge_play(("challenge 42", "drop 0 spawn", "save", "breakdown",
                            "audit " + token, "audit TET1:0:9s", "audit TET1:00:0s",
                            "audit TET1:0:" + ",".join(["0s"] * 257),
                            "save", "load " + token, "score", "breakdown", "quit"))
assert explained[3][-1] == explained[9][-1] == "SAVE TET1:42:0s", explained
assert explained[4][-1].startswith("BREAKDOWN points=") and "clear=0 lines=0 turns=1" in explained[4][-1], explained
details = " points=242 drop=142 clear=100 lines=1 turns=4 singles=1 doubles=0 triples=0 quads=0 streak=1"
assert explained[5][-1] == "AUDIT" + details and explained[5][:-1] == explained[3][:-1], explained
assert explained[6][-1] == "ERROR checkpoint replay refused", explained
assert explained[7][-1] == explained[8][-1] == "ERROR invalid checkpoint", explained
assert all(f[:-1] == explained[3][:-1] for f in explained[4:10]), explained
assert explained[10][-1] == "RESTORED" and explained[11][-1] == "SCORE points=242 lines=1 turns=4", explained
assert explained[12][-1] == "BREAKDOWN" + details, explained
print("ID_TETROMINO_NATIVE_AUDIT_OK")
