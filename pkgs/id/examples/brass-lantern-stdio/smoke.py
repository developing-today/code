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
