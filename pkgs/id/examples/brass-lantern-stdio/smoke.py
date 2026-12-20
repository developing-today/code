"""Play and restore the Brass Lantern story through the native host."""

from pathlib import Path
import subprocess
import sys

commands = (
    "save", "n", "take lantern", "e", "take oil", "light lantern",
    "w", "n", "save", "restore BL9:E0000", "ring bell",
    "restore BL1:E0000", "look", "quit",
)
native = Path(sys.argv[1]).resolve(strict=True)
result = subprocess.run(
    [str(native)], input="\n".join(commands) + "\n", check=True,
    capture_output=True, text=True, timeout=20,
)
lines = result.stdout.splitlines()
assert len(lines) == len(commands) + 1, lines
assert lines[0].startswith("BRASS LANTERN: A brass lantern hangs in the entry."), lines
assert lines[1] == "SAVE BL1:E0000", lines
assert lines[2] == "The stair is too dark. Bring a light.", lines
assert lines[6] == "The lantern casts a warm circle of light.", lines
assert lines[8].startswith("Lantern light reveals a signal bell."), lines
assert lines[9:12] == [
    "SAVE BL1:V1010",
    "ERROR invalid checkpoint",
    "The bell rings above the fog. The harbor answers.",
], lines
assert lines[12].startswith("RESTORED A brass lantern hangs in the entry."), lines
assert lines[13].startswith("A brass lantern hangs in the entry."), lines
assert lines[14] == "BYE brass-lantern", lines
print("ID_BRASS_STDIO_OK")

rescue = (
    "next", "restore BL1:V1011", "next", "save", "throw line", "east", "read log",
    "take line", "west", "throw line", "north", "aim west", "aim east", "south",
    "save", "restore BL2:T111", "save", "throw line", "next", "save", "restart",
    "save", "restore BL2:P111", "look", "restore BL1:E0000", "save", "quit",
)
result = subprocess.run(
    [str(native)], input="\n".join(rescue) + "\n", check=True,
    capture_output=True, text=True, timeout=20,
)
trail = result.stdout.splitlines()
assert len(trail) == len(rescue) + 1, trail
assert trail[1] == "Ring the signal bell before starting the rescue.", trail
assert trail[3].startswith("HARBOR RESCUE:") and trail[4] == "SAVE BL2:P000", trail
assert trail[5].startswith("You need something to throw.") and "lies east" in trail[7], trail
assert trail[10].startswith("The pilot cannot see the line.") and "empty breakwater" in trail[12], trail
assert trail[15:18] == ["SAVE BL2:P110", "ERROR invalid checkpoint", "SAVE BL2:P110"], trail
assert trail[18:21] == ["The pilot catches the line. You pull them to safety.",
                       "You finished both Brass Lantern episodes.", "SAVE BL2:P111"], trail
assert trail[21] == trail[3] and trail[22] == "SAVE BL2:P000", trail
assert trail[23:25] == ["RESTORED The rescued pilot rests on the pier.", "The rescued pilot rests on the pier."], trail
assert trail[26] == "SAVE BL1:E0000" and trail[27] == "BYE brass-lantern", trail
print("ID_BRASS_HARBOR_OK")
