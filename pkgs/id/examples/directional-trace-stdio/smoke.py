"""Drive the deterministic directional trace using line-mode events."""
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
