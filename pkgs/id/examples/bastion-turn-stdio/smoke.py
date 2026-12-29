"""Play both rescue puzzles through the actual standalone terminal."""
# Native stdio smoke test for `main.roc`/`build.sh` on `../roc-stdio/platform.roc`;
# invokes no Wasm guest ABI exports (see `../roc-world/ABI.md` for Wasm32 ABI v1).
from pathlib import Path
import re
import subprocess
import sys

exe = Path(sys.argv[1]).resolve(strict=True)

def transcript(orders):
    run = subprocess.run([str(exe)], input="\n".join(orders) + "\n", check=True,
                         capture_output=True, text=True, timeout=20)
    frames = [part.splitlines() for part in re.split(r"(?m)(?=^BASTION TURN )", run.stdout)
              if part.startswith("BASTION TURN ")]
    assert len(frames) == len(orders) + 1 and all(len(frame) == 7 for frame in frames), frames
    return frames

canal = transcript(("e", "s", "e", "seal", "n", "wait", "e", "wait", "e", "s", "seal", "n", "w", "w",
                    "seal", "restart", "quit"))
assert canal[0][1] == "R ~ . ." and canal[1][:-1] == canal[0][:-1], canal
assert canal[1][-1] == "REFUSED flooded next turn", canal
assert canal[3][:-1] == canal[2][:-1] and canal[3][-1] == "REFUSED wall", canal
assert canal[14][0] == "BASTION TURN canal turn=12/14 sealed=2/2", canal
assert canal[14][-1] == "EVACUATED both valves sealed", canal
assert canal[15][:-1] == canal[14][:-1] and canal[15][-1].startswith("Mission ended"), canal
assert canal[16][:-1] == canal[0][:-1], canal
print("ID_BASTION_CANAL_NATIVE_OK")

relay = transcript(("relay", "n", "seal", "s", "wait", "e", "wait", "e", "n", "seal", "s", "e", "quit"))
assert relay[12][0] == "BASTION TURN relay turn=11/13 sealed=2/2", relay
assert relay[12][-1] == "EVACUATED both valves sealed", relay
assert relay[-1][-1] == "BYE bastion-turn", relay

late = transcript(("relay", *("wait",)*13, "n", "restart", "quit"))
assert late[14][0] == "BASTION TURN relay turn=13/13 sealed=0/2", late
assert late[14][-1] == "OUT OF TIME" and late[15][:-1] == late[14][:-1], late
assert late[16][:-1] == relay[1][:-1], late
print("ID_BASTION_RELAY_NATIVE_OK")

saved = transcript(("e", "s", "e", "seal", "checkpoint", "quit"))
token = saved[5][-1]
assert token == "BT1|canal|s,seal", saved
done = "BT1|relay|n,seal,s,wait,e,wait,e,n,seal,s,e"
deadline = "BT1|relay|" + ",".join(["wait"] * 13)
invalid = ("BT0|canal|s,seal", "BT1|quiet|-", "BT1|canal|", "BT1|canal|seal",
           "BT1|canal|e", done + ",wait", deadline + ",wait", "X" * 100)
loaded = transcript(("load|" + token, *("load|" + item for item in invalid), "checkpoint",
                     "n", "wait", "e", "wait", "e", "s", "seal", "n", "w", "w",
                     "load|" + done, "n", "load|" + deadline, "restart", "checkpoint", "quit"))
assert loaded[1][:-1] == saved[5][:-1] and loaded[1][-1] == "CHECKPOINT restored", loaded
for frame in loaded[2:2 + len(invalid)]:
    assert frame[:-1] == loaded[1][:-1] and frame[-1].startswith("Invalid checkpoint"), frame
tail = loaded[2 + len(invalid):]
assert tail[0][-1] == token and tail[10][-1] == "EVACUATED both valves sealed", tail
assert tail[11][0] == "BASTION TURN relay turn=11/13 sealed=2/2", tail
assert tail[12][:-1] == tail[11][:-1] and tail[12][-1].startswith("Mission ended"), tail
assert tail[13][0] == "BASTION TURN relay turn=13/13 sealed=0/2", tail
assert tail[15][-1] == "BT1|relay|-", tail
print("ID_BASTION_CHECKPOINT_OK")

tidegate = transcript(("tidegate", "s", "seal", "wait", "w", "s", "seal", "w", "s", "wait", "s",
                       "wait", "w", "w", "checkpoint", "quit"))
assert tidegate[7][0] == "BASTION TURN tidegate turn=6/12 sealed=2/2", tidegate
assert tidegate[8][:-1] == tidegate[9][:-1] == tidegate[7][:-1], tidegate
assert tidegate[8][-1] == tidegate[9][-1] == "REFUSED flooded next turn", tidegate
assert tidegate[14][0] == "BASTION TURN tidegate turn=11/12 sealed=2/2", tidegate
assert tidegate[14][-1] == "EVACUATED both valves sealed", tidegate
token = tidegate[15][-1]
assert token == "BT1|tidegate|s,seal,wait,w,s,seal,wait,s,wait,w,w", tidegate
opened = transcript(("load|" + token, "s", "restart", "checkpoint", "quit"))
assert opened[1][:-1] == tidegate[14][:-1] and opened[1][-1] == "CHECKPOINT restored", opened
assert opened[2][-1].startswith("Mission ended") and opened[4][-1] == "BT1|tidegate|-", opened
print("ID_BASTION_TIDEGATE_NATIVE_OK")

orders = transcript(("orders", "s", "orders", "seal", "orders", "load|BT1|tidegate|s,seal,wait,w,s,seal",
                     "orders", "load|" + token, "orders", "quit"))
assert orders[1][:-1] == orders[0][:-1] and orders[1][-1] == "ORDERS s, wait", orders
assert orders[3][:-1] == orders[2][:-1] and orders[3][-1] == "ORDERS n, s, wait, seal", orders
assert orders[5][:-1] == orders[4][:-1] and orders[5][-1] == "ORDERS n, s, wait", orders
assert orders[7][:-1] == orders[6][:-1] and orders[7][-1] == "ORDERS n, wait", orders
assert orders[9][:-1] == orders[8][:-1] and orders[9][-1] == "ORDERS none", orders
print("ID_BASTION_ORDERS_NATIVE_OK")

undo = transcript(("undo", "e", "s", "seal", "seal", "undo", "checkpoint", "seal",
                   "load|" + done, "undo", "checkpoint", "e", "load|" + deadline,
                   "undo", "checkpoint", "wait", "quit"))
assert undo[1][:-1] == undo[0][:-1] and undo[1][-1] == "Nothing to undo.", undo
assert undo[2][:-1] == undo[0][:-1] and undo[5][:-1] == undo[4][:-1], undo
assert undo[6][:-1] == undo[3][:-1] and undo[6][-1] == "UNDONE", undo
assert undo[7][-1] == "BT1|canal|s" and undo[8][:-1] == undo[4][:-1], undo
assert undo[10][0] == "BASTION TURN relay turn=10/13 sealed=2/2", undo
assert undo[11][-1] == done.rsplit(",", 1)[0] and undo[12][:-1] == undo[9][:-1], undo
assert undo[12][-1] == "EVACUATED both valves sealed", undo
assert undo[14][0] == "BASTION TURN relay turn=12/13 sealed=0/2", undo
assert undo[15][-1] == deadline.rsplit(",", 1)[0] and undo[16][-1] == "OUT OF TIME", undo
print("ID_BASTION_UNDO_NATIVE_OK")

near = done.rsplit(",", 1)[0]
stranded = deadline.rsplit(",", 1)[0]
guided = transcript(("load|" + near, "hint", "hint", "checkpoint", "e", "hint",
                     "load|" + stranded, "hint", "checkpoint", "quit"))
assert guided[1][:-1] == guided[2][:-1] == guided[3][:-1], guided
assert guided[2][-1] == guided[3][-1] == "HINT try e" and guided[4][-1] == near, guided
assert guided[5][-1] == "EVACUATED both valves sealed", guided
assert guided[6][:-1] == guided[5][:-1] and guided[6][-1] == "HINT already evacuated", guided
assert guided[8][:-1] == guided[7][:-1], guided
assert guided[8][-1] == "HINT no route within remaining turns" and guided[9][-1] == stranded, guided
print("ID_BASTION_HINT_NATIVE_OK")
