"""Exercise the native terminal application through its public commands."""
# Subprocess stdin/stdout smoke harness for the native `roc-stdio` binary;
# invokes no `roc_init`/`roc_update`/`roc_view` callbacks or Wasm32 guest ABI
# exports directly (see `../roc-stdio/platform.roc`, `../roc-stdio/README.md`,
# and `../roc-world/ABI.md`).

from pathlib import Path
import re
import subprocess
import sys

commands = ("hint", "swap 5 6", "swap 1 7", "restart", "quit")
native = Path(sys.argv[1]).resolve(strict=True)
result = subprocess.run(
    [str(native)], input="\n".join(commands) + "\n", check=True,
    capture_output=True, text=True, timeout=20,
)
frames = [part.splitlines() for part in
          re.split(r"(?m)(?=^PRISM MATCH )", result.stdout)
          if part.startswith("PRISM MATCH ")]
assert len(frames) == len(commands) + 1, frames
fresh, hint, refused, played, restarted, bye = frames
assert all(len(frame) == 8 for frame in frames), frames
assert fresh[0] == "PRISM MATCH ready cleared=0", fresh
assert hint[:-1] == fresh[:-1] and hint[-1] == "HINT swap 1 7", hint
assert refused[:-1] == fresh[:-1] and refused[-1].startswith("ERROR swap refused"), refused
assert played[0] == "PRISM MATCH ready cleared=3" and played[-1] == "CLEARED 3 in 1 wave(s)", played
assert all(item.split(":")[1] in "123456" for row in played[1:7] for item in row.split()), played
assert restarted == fresh and bye[-1] == "BYE prism-match", (restarted, bye)
print("ID_PRISM_STDIO_OK")

dead = "123456345612561234123456345612561234"
recover_commands = ("shuffle", "layout 1", "layout " + dead, "hint", "shuffle", "hint", "restart", "quit")
recover_run = subprocess.run(
    [str(native)], input="\n".join(recover_commands) + "\n", check=True,
    capture_output=True, text=True, timeout=20,
)
recovery = [part.splitlines() for part in
            re.split(r"(?m)(?=^PRISM MATCH )", recover_run.stdout)
            if part.startswith("PRISM MATCH ")]
assert len(recovery) == len(recover_commands) + 1, recovery
assert recovery[1][:-1] == recovery[2][:-1] == recovery[0][:-1], recovery
assert recovery[1][-1] == "Board already has a legal swap.", recovery
assert recovery[2][-1] == "ERROR layout needs 36 digits from 1 to 6", recovery
assert recovery[3][-1] == "PRACTICE layout loaded", recovery
assert recovery[4][:-1] == recovery[3][:-1] and recovery[4][-1].startswith("No legal swaps."), recovery
assert recovery[5][-1] == "SHUFFLED: legal swap available.", recovery
tiles = [item.split(":")[1] for row in recovery[5][1:7] for item in row.split()]
assert sorted(tiles) == sorted(dead) and "".join(tiles) != dead, recovery
assert recovery[6][:-1] == recovery[5][:-1] and recovery[6][-1].startswith("HINT swap "), recovery
assert recovery[7] == recovery[0] and recovery[8][-1] == "BYE prism-match", recovery
print("ID_PRISM_NATIVE_SHUFFLE_OK")

undo_commands = ("undo", "swap 1 7", "swap 0 35", "undo", "undo", "swap 1 7",
                 "layout " + dead, "undo", "restart", "undo", "quit")
undo_run = subprocess.run(
    [str(native)], input="\n".join(undo_commands) + "\n", check=True,
    capture_output=True, text=True, timeout=20,
)
undo_frames = [part.splitlines() for part in
               re.split(r"(?m)(?=^PRISM MATCH )", undo_run.stdout)
               if part.startswith("PRISM MATCH ")]
assert len(undo_frames) == len(undo_commands) + 1, undo_frames
assert undo_frames[1][:-1] == fresh[:-1] and undo_frames[1][-1] == "No swap to undo."
assert undo_frames[2] == played and undo_frames[3][:-1] == played[:-1], undo_frames
assert undo_frames[4][:-1] == fresh[:-1] and undo_frames[4][-1] == "UNDID last swap."
assert undo_frames[5] == undo_frames[1] and undo_frames[6] == played, undo_frames
assert undo_frames[7][-1] == "PRACTICE layout loaded" and undo_frames[8][-1] == "No swap to undo."
assert undo_frames[7][:-1] == undo_frames[8][:-1], undo_frames
assert undo_frames[9] == fresh and undo_frames[10] == undo_frames[1], undo_frames
assert undo_frames[11][-1] == "BYE prism-match", undo_frames
print("ID_PRISM_NATIVE_UNDO_OK")

saved_run = subprocess.run(
    [str(native)], input="save\nswap 1 7\nsave\nquit\n", check=True,
    capture_output=True, text=True, timeout=20,
)
tokens = [line.removeprefix("SAVE ") for line in saved_run.stdout.splitlines() if line.startswith("SAVE ")]
assert len(tokens) == 2 and all(token.startswith("PM1:") for token in tokens), tokens
checkpoint_commands = (
    "swap 1 7", "load " + tokens[0], "undo", "save", "swap 1 7", "save",
    "load " + tokens[1][:-1] + "0", "save", "load " + tokens[1], "undo", "restart", "quit",
)
result = subprocess.run(
    [str(native)], input="\n".join(checkpoint_commands) + "\n", check=True,
    capture_output=True, text=True, timeout=20,
)
saved = [part.splitlines() for part in
         re.split(r"(?m)(?=^PRISM MATCH )", result.stdout)
         if part.startswith("PRISM MATCH ")]
assert len(saved) == len(checkpoint_commands) + 1, saved
assert saved[2][:-1] == fresh[:-1] and saved[2][-1] == "RESTORED", saved
assert saved[3][-1] == "No swap to undo." and saved[4][-1] == "SAVE " + tokens[0], saved
assert saved[1] == saved[5] and saved[6][-1] == saved[8][-1] == "SAVE " + tokens[1], saved
assert saved[7][-1] == "ERROR invalid checkpoint" and saved[7][:-1] == saved[6][:-1], saved
assert saved[9][:-1] == played[:-1] and saved[9][-1] == "RESTORED", saved
assert saved[10][-1] == "No swap to undo." and saved[11] == fresh and saved[12][-1] == "BYE prism-match", saved
print("ID_PRISM_CHECKPOINT_OK")

def native_frames(commands):
    result = subprocess.run([str(native)], input="\n".join(commands) + "\n",
                            check=True, capture_output=True, text=True, timeout=20)
    return [part.splitlines() for part in re.split(r"(?m)(?=^PRISM MATCH )", result.stdout)
            if part.startswith("PRISM MATCH ")]

pick = native_frames(("swap 1 7", "hint", "quit"))[2][-1]
assert pick.startswith("HINT swap "), pick
next_swap = pick.removeprefix("HINT ")
history = native_frames(("swap 1 7", "save", next_swap, "save", "swap 0 35",
                         "undo", "save", "undo", "save", "undo",
                         "swap 1 7", next_swap, "save", "quit"))
assert history[3][0] != history[1][0] and history[5][:-1] == history[3][:-1], history
assert history[6][:-1] == played[:-1] and history[6][-1] == "UNDID last swap.", history
assert history[7][-1] == history[2][-1] == "SAVE " + tokens[1], history
assert history[8][:-1] == fresh[:-1] and history[9][-1] == "SAVE " + tokens[0], history
assert history[10][-1] == "No swap to undo." and history[11] == played, history
assert history[12] == history[3] and history[13][-1] == history[4][-1], history
print("ID_PRISM_UNDO_HISTORY_OK")

visible = native_frames(("save", "moves", "hint", "save", "layout " + dead, "moves",
                         "shuffle", "moves", "undo", "quit"))
listing = visible[2][-1]
assert listing.startswith("MOVES first wave: 1 7=3") and visible[3][-1] == "HINT swap 1 7", visible
moves_text, best_text = listing.removeprefix("MOVES first wave: ").split(" | best ")
moves = [tuple(map(int, match.groups()))
         for entry in moves_text.split("; ")
         if (match := re.fullmatch(r"(\d+) (\d+)=(\d+)", entry))]
assert len(moves) == len(moves_text.split("; ")) and len(moves) == len({(a, b) for a, b, _ in moves}), visible
assert all(count >= 3 and 0 <= a < b < 36 for a, b, count in moves), visible
best = max(moves, key=lambda move: move[2])
assert best_text == f"{best[0]} {best[1]}={best[2]}", visible
assert visible[4] == visible[1] and visible[6][-1] == "No legal swaps. Type shuffle or restart.", visible
assert visible[8][-1].startswith("MOVES first wave:") and visible[9][-1] == "No swap to undo.", visible
played_best = native_frames((f"swap {best[0]} {best[1]}", "quit"))
assert int(re.match(r"CLEARED (\d+)", played_best[1][-1])[1]) >= best[2], played_best
print("ID_PRISM_NATIVE_MOVES_OK")
