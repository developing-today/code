"""Drive the deterministic directional trace using line-mode events."""
# Native stdio smoke test for `main.roc`/`build.sh` on `../roc-stdio/platform.roc`;
# invokes no Wasm guest ABI exports (see `../roc-world/ABI.md` for Wasm32 ABI v1).
from pathlib import Path
import re
import subprocess
import sys

exe = Path(sys.argv[1]).resolve(strict=True)
cmd = ("press key e", "press touch e", "release key e", "press pad w", "press touch n",
       "release pad w", "press touch n", "press bogus w", "cancel touch", "press pad s",
       "press key w", "cancel pad", "blur", "quit")
result = subprocess.run([str(exe)], input="\n".join(cmd) + "\n",
                        capture_output=True, check=True, text=True, timeout=20)
frames = [part.splitlines() for part in re.split(r"(?m)(?=^INPUT )", result.stdout)
          if part.startswith("INPUT ")]
assert len(frames) == len(cmd) + 1 and all(len(frame) == 3 for frame in frames), frames
axes = [(0,0),(1,0),(1,0),(1,0),(0,0),(0,-1),(1,-1),(1,-1),(1,-1),
        (0,0),(0,1),(-1,1),(-1,0),(0,0),(0,0)]
assert all(frame[0] == f"INPUT x={x} y={y}" for frame,(x,y) in zip(frames, axes)), frames
assert frames[3][1] == "key=---- pad=---- touch=-E--", frames
assert frames[7][:-1] == frames[6][:-1] and frames[8][:-1] == frames[7][:-1], frames
assert frames[8][-1] == "ERROR unknown source or direction", frames
assert frames[13][1] == "key=---- pad=---- touch=----" and frames[14][-1] == "BYE directional-trace", frames
print("ID_DIRECTIONAL_TRACE_NATIVE_OK")

cmd = ("press key n", "contact 1 e", "contact 2 e", "lift 1", "contact 2 w",
       "lift 4294967296", "contact 01 e", "press touch s", "lift 2", "contact 0 e",
       "cancel touch", "contact 4294967295 n", "blur", "quit")
result = subprocess.run([str(exe)], input="\n".join(cmd) + "\n",
                        capture_output=True, check=True, text=True, timeout=20)
frames = [part.splitlines() for part in re.split(r"(?m)(?=^INPUT )", result.stdout)
          if part.startswith("INPUT ")]
assert len(frames) == len(cmd) + 1 and all(len(frame) == 3 for frame in frames), frames
axes = [(0,0),(0,-1),(1,-1),(1,-1),(1,-1),(-1,-1),(-1,-1),(-1,-1),
        (0,0),(0,0),(1,-1),(0,-1),(0,-1),(0,0),(0,0)]
assert all(frame[0] == f"INPUT x={x} y={y}" for frame,(x,y) in zip(frames, axes)), frames
assert frames[6][-1] == "ERROR invalid contact ID", frames
assert frames[7][-1] == "ERROR invalid contact ID or direction", frames
assert frames[9][-1] == "No tracked contacts." and frames[9][1].endswith("touch=--S-"), frames
assert frames[11][1].startswith("key=N---") and frames[11][1].endswith("touch=----"), frames
print("ID_DIRECTIONAL_TRACE_CONTACTS_OK")
