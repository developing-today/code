"""Exercise the native terminal application through its public commands."""
# Native stdio smoke test for `main.roc`/`build.sh` on `../roc-stdio/platform.roc`;
# invokes no Wasm guest ABI exports (see `../roc-world/ABI.md` for Wasm32 ABI v1).

from pathlib import Path
import re
import subprocess
import sys

commands = ("word 4 5", "word 12 7", "e", "e", "word 7 12", "restart", "quit")
native = Path(sys.argv[1]).resolve(strict=True)
result = subprocess.run(
    [str(native)], input="\n".join(commands) + "\n", check=True,
    capture_output=True, text=True, timeout=20,
)
frames = [part.splitlines() for part in
          re.split(r"(?m)(?=^AXIOM BLOCKS )", result.stdout)
          if part.startswith("AXIOM BLOCKS ")]
assert len(frames) == len(commands) + 1, frames
fresh, invalid, rule, first, won, locked, restarted, bye = frames
assert fresh[0] == "AXIOM BLOCKS level=1 playing rules=2", fresh
assert invalid[:-1] == fresh[:-1] and invalid[-1] == "ERROR word shift refused", invalid
assert rule[0] == "AXIOM BLOCKS level=1 playing rules=3" and "7:GOAL" in rule[2], rule
assert first[1] == "AVATAR@11 CRATE@12 GATE@12", first
assert won[0] == "AXIOM BLOCKS level=1 won rules=3" and won[1] == "AVATAR@12 CRATE@13 GATE@12", won
assert locked[:-1] == won[:-1] and locked[-1].startswith("Already won"), locked
assert restarted == fresh and bye[-1] == "BYE axiom-blocks", (restarted, bye)
print("ID_AXIOM_STDIO_OK")

harder = (
    "next", "word 12 7", "e", "e", "next", "e",
    "word 17 18", "word 12 7", "e", "e", "e", "restart", "next", "quit",
)
result = subprocess.run(
    [str(native)], input="\n".join(harder) + "\n", check=True,
    capture_output=True, text=True, timeout=20,
)
levels = [part.splitlines() for part in
          re.split(r"(?m)(?=^AXIOM BLOCKS )", result.stdout)
          if part.startswith("AXIOM BLOCKS ")]
assert len(levels) == len(harder) + 1, levels
assert levels[1][-1] == "Finish this puzzle before advancing.", levels
assert levels[5][0] == "AXIOM BLOCKS level=2 playing rules=2", levels
assert levels[6][:-1] == levels[5][:-1] and levels[6][-1] == "ERROR movement refused", levels
assert levels[7][0] == "AXIOM BLOCKS level=2 playing rules=1", levels
assert levels[8][0] == "AXIOM BLOCKS level=2 playing rules=2", levels
assert levels[11][0] == "AXIOM BLOCKS level=2 won rules=2" and "AVATAR@13" in levels[11][1], levels
assert levels[12] == levels[5], levels
assert levels[13][-1] == "Finish this puzzle before advancing.", levels
print("ID_AXIOM_PUZZLE_TWO_OK")

undos = (
    "word 4 5", "undo", "word 12 7", "e", "undo", "undo",
    "word 12 7", "e", "e", "undo", "next", "e", "next", "undo", "quit",
)
result = subprocess.run(
    [str(native)], input="\n".join(undos) + "\n", check=True,
    capture_output=True, text=True, timeout=20,
)
history = [part.splitlines() for part in
           re.split(r"(?m)(?=^AXIOM BLOCKS )", result.stdout)
           if part.startswith("AXIOM BLOCKS ")]
assert len(history) == len(undos) + 1, history
assert history[1][-1] == "ERROR word shift refused" and history[2][-1] == "Nothing to undo.", history
assert history[5][:-1] == history[3][:-1] and history[5][-1] == "UNDONE", history
assert history[6][:-1] == history[0][:-1] and history[6][-1] == "UNDONE", history
assert history[9][0] == "AXIOM BLOCKS level=1 won rules=3", history
assert history[10][:-1] == history[8][:-1] and history[11][-1] == "Finish this puzzle before advancing.", history
assert history[13][0] == "AXIOM BLOCKS level=2 playing rules=2", history
assert history[14][:-1] == history[13][:-1] and history[14][-1] == "Nothing to undo.", history
print("ID_AXIOM_UNDO_OK")

transfer = (
    "word 12 7", "e", "e", "next", "word 17 18", "word 12 7", "e", "e", "e", "next",
    "next", "undo", "e", "word 2 7", "e", "word 1 6", "e", "e",
    "undo", "next", "e", "next", "restart", "undo", "quit",
)
result = subprocess.run(
    [str(native)], input="\n".join(transfer) + "\n", check=True,
    capture_output=True, text=True, timeout=20,
)
third = [part.splitlines() for part in
         re.split(r"(?m)(?=^AXIOM BLOCKS )", result.stdout)
         if part.startswith("AXIOM BLOCKS ")]
assert len(third) == len(transfer) + 1, third
assert third[10][0] == "AXIOM BLOCKS level=3 playing rules=3", third
assert third[11][-1] == "Finish this puzzle before advancing.", third
assert third[12][-1] == "Nothing to undo." and third[13][-1] == "ERROR movement refused", third
assert third[14][0] == "AXIOM BLOCKS level=3 playing rules=2", third
assert third[15][-1] == "ERROR movement refused; no active YOU rule", third
assert third[16][0] == "AXIOM BLOCKS level=3 playing rules=3" and "5:CRATE 6:IS 7:YOU" in third[16][2], third
assert "AVATAR@10 CRATE@8 GATE@9" in third[17][1], third
assert third[18][0] == "AXIOM BLOCKS level=3 won rules=3" and "AVATAR@10 CRATE@9 GATE@9" in third[18][1], third
assert third[19][:-1] == third[17][:-1] and third[19][-1] == "UNDONE", third
assert third[20][-1] == "Finish this puzzle before advancing." and third[21] == third[18], third
assert third[22][-1] == "You solved all available puzzles." and third[23] == third[10], third
assert third[24][-1] == "Nothing to undo." and third[25][-1] == "BYE axiom-blocks", third
print("ID_AXIOM_TRANSFER_OK")

saved = (
    "save", "load AX1:3:2.7,1.6,e,e", "save", "undo", "save", "e",
    "load AX1:3:2.7,1.6,e,e,e", "load AX1:3:02.7", "load AX1:3:0.3",
    "load AX1:3:", "load AX1:4:-", "save", "load AX1:2:-", "undo", "save", "quit",
)
result = subprocess.run(
    [str(native)], input="\n".join(saved) + "\n", check=True,
    capture_output=True, text=True, timeout=20,
)
proof = [part.splitlines() for part in
         re.split(r"(?m)(?=^AXIOM BLOCKS )", result.stdout)
         if part.startswith("AXIOM BLOCKS ")]
assert len(proof) == len(saved) + 1, proof
assert proof[1][-1] == "SAVE AX1:1:-", proof
assert proof[2][:-1] == third[18][:-1] and proof[2][-1] == "RESTORED", proof
assert proof[3][-1] == "SAVE AX1:3:2.7,1.6,e,e", proof
assert proof[4][:-1] == third[17][:-1] and proof[5][-1] == "SAVE AX1:3:2.7,1.6,e", proof
assert proof[6] == third[18], proof
assert all(frame[:-1] == proof[6][:-1] and frame[-1] == "ERROR invalid checkpoint"
           for frame in proof[7:12]), proof
assert proof[12][-1] == proof[3][-1], proof
assert proof[13][:-1] == levels[5][:-1] and proof[14][-1] == "Nothing to undo.", proof
assert proof[15][-1] == "SAVE AX1:2:-" and proof[16][-1] == "BYE axiom-blocks", proof

moves = ["12.13", "13.12"] * 128
large = "AX1:1:" + ",".join(moves)
too_large = large + ",12.13"
result = subprocess.run(
    [str(native)], input=f"load {too_large}\nload {large}\nword 12 13\nsave\nundo\nsave\nquit\n",
    check=True, capture_output=True, text=True, timeout=20,
)
limit = result.stdout.splitlines()
assert "ERROR invalid checkpoint" in limit and "RESTORED" in limit, limit
assert "Checkpoint turn limit; undo or restart." in limit and "SAVE " + large in limit, limit
assert "SAVE AX1:1:" + ",".join(moves[:-1]) in limit, limit
print("ID_AXIOM_CHECKPOINT_OK")

commands = ("preview word 4 5", "preview word 12 7", "save", "undo", "word 12 7",
            "preview e", "e", "preview e", "save", "e", "preview w", "undo", "quit")
result = subprocess.run(
    [str(native)], input="\n".join(commands) + "\n", check=True,
    capture_output=True, text=True, timeout=20,
)
preview = [part.splitlines() for part in
           re.split(r"(?m)(?=^AXIOM BLOCKS )", result.stdout)
           if part.startswith("AXIOM BLOCKS ")]
assert len(preview) == len(commands) + 1, preview
assert preview[1][-1] == "PREVIEW: ERROR word shift refused" and preview[1][:-1] == fresh[:-1], preview
assert preview[2][-1].startswith("PREVIEW: WORD shifted rules=3;") and preview[2][:-1] == fresh[:-1], preview
assert preview[3][-1] == "SAVE AX1:1:-" and preview[4][-1] == "Nothing to undo.", preview
assert preview[5] == rule and preview[6][:-1] == rule[:-1], preview
assert preview[6][-1] == "PREVIEW: MOVE accepted rules=3; AVATAR@11 CRATE@12 GATE@12", preview
assert preview[7] == first and preview[8][:-1] == first[:-1], preview
assert preview[8][-1].startswith("PREVIEW: WON:") and preview[8][-1].endswith("AVATAR@12 CRATE@13 GATE@12"), preview
assert preview[9][-1] == "SAVE AX1:1:12.7,e" and preview[10] == won, preview
assert preview[11][-1] == "PREVIEW: Already won. Type restart.", preview
assert preview[12][:-1] == first[:-1] and preview[12][-1] == "UNDONE", preview
print("ID_AXIOM_PREVIEW_OK")
