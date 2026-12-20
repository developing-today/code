"""Run a complete Ember Engine workshop practice session."""
from pathlib import Path
import re
import subprocess
import sys

binary = Path(sys.argv[1]).resolve(strict=True)
commands = ("kiln", "bellows", "gather", "gather", "kiln", "fuel", "gather", "gather",
            "fuel", "work", "bellows") + ("gather",) * 4 + ("fuel", "fuel", "shift",
            "gather", "gather", "fuel", "shift", "restart", "quit")
run = subprocess.run([str(binary)], input="\n".join(commands) + "\n",
                     text=True, check=True, capture_output=True, timeout=20)
frames = [block.splitlines() for block in re.split(r"(?m)(?=^EMBER ENGINE )", run.stdout)
          if block.startswith("EMBER ENGINE ")]
assert len(frames) == len(commands) + 1 and all(len(f) == 4 for f in frames), frames
assert frames[0][0] == "EMBER ENGINE milestone=in-progress ticks=0", frames
assert frames[1][:-1] == frames[0][:-1] and frames[1][-1] == "NEED 6 ore for a kiln", frames
assert frames[2][:-1] == frames[0][:-1] and frames[2][-1] == "BUILD a kiln first", frames
assert frames[5][2] == "kiln=built bellows=none" and frames[6][-1] == "NEED more wood", frames
assert frames[10][1] == "ore=2 wood=3 fuel=0 ingots=4 total=4", frames
assert frames[11][1] == "ore=2 wood=3 fuel=0 ingots=0 total=4", frames
assert frames[11][2] == "kiln=built bellows=built", frames
assert frames[18][0] == "EMBER ENGINE milestone=in-progress ticks=24", frames
assert frames[18][1] == "ore=0 wood=9 fuel=1 ingots=14 total=18", frames
assert frames[22][0] == "EMBER ENGINE milestone=complete ticks=44", frames
assert frames[22][1] == "ore=0 wood=12 fuel=2 ingots=20 total=24", frames
assert frames[23] == frames[0] and frames[24][-1] == "BYE ember-engine", frames
print("ID_EMBER_ENGINE_NATIVE_OK")
