"""Play both rescue puzzles through the actual standalone terminal."""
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
