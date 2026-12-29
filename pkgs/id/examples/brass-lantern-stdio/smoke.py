"""Play and restore the Brass Lantern story through the native host."""
# Native stdio smoke test for `main.roc`/`build.sh` on `../roc-stdio/platform.roc`;
# invokes no Wasm guest ABI exports (see `../roc-world/ABI.md` for Wasm32 ABI v1).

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
    "save", "restore BL2:T111", "save", "throw line", "chapters", "save", "restart",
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
                       "CHAPTER 2/3: Harbor Rescue complete. Use next for Floodgate Watch.", "SAVE BL2:P111"], trail
assert trail[21] == trail[3] and trail[22] == "SAVE BL2:P000", trail
assert trail[23:25] == ["RESTORED The rescued pilot rests on the pier.", "The rescued pilot rests on the pier."], trail
assert trail[26] == "SAVE BL1:E0000" and trail[27] == "BYE brass-lantern", trail
print("ID_BRASS_HARBOR_OK")

guidance = (
    "save", "chapters", "hint", "?", "save", "restore BL1:V1011", "chapters",
    "hint", "next", "chapters", "east", "read harbor log", "take rope",
    "west", "north", "hint", "aim east", "south", "hint", "save",
    "throw line", "chapters", "quit",
)
result = subprocess.run(
    [str(native)], input="\n".join(guidance) + "\n", check=True,
    capture_output=True, text=True, timeout=20,
)
guide = result.stdout.splitlines()
assert len(guide) == len(guidance) + 1, guide
assert guide[1] == guide[5] == "SAVE BL1:E0000", guide
assert guide[2].startswith("CHAPTER 1/3: Signal Bell.") and "look for a lantern" in guide[3].lower(), guide
assert "chapters" in guide[4] and "hint" in guide[4], guide
assert "Signal Bell complete" in guide[7] and "Use next" in guide[8], guide
assert guide[10].startswith("CHAPTER 2/3: Harbor Rescue.") and "channel lies east" in guide[12], guide
assert "coil the floating rescue line" in guide[13] and "named in the shed log" in guide[16], guide
assert "Throw the rescue line from here" in guide[19] and guide[20] == "SAVE BL2:P110", guide
assert guide[22] == "CHAPTER 2/3: Harbor Rescue complete. Use next for Floodgate Watch." and guide[23] == "BYE brass-lantern", guide
print("ID_BRASS_WAYFINDING_OK")

undo_commands = (
    "n", "undo", "take lantern", "hint", "restore bad", "save", "undo", "save",
    "restore BL1:V1011", "next", "undo", "east", "read log", "take line",
    "save", "undo", "save", "undo", "save", "restart", "undo", "quit",
)
undo_run = subprocess.run(
    [str(native)], input="\n".join(undo_commands) + "\n", check=True,
    capture_output=True, text=True, timeout=20,
)
undo_lines = undo_run.stdout.splitlines()
assert len(undo_lines) == len(undo_commands) + 1, undo_lines
assert undo_lines[2] == "No action to undo." and undo_lines[5] == "ERROR invalid checkpoint", undo_lines
assert undo_lines[6].startswith("SAVE BL1:") and undo_lines[6] != "SAVE BL1:E0000", undo_lines
assert undo_lines[7].startswith("UNDONE ") and undo_lines[8] == "SAVE BL1:E0000", undo_lines
assert undo_lines[11] == "No action to undo.", undo_lines
assert undo_lines[15].startswith("SAVE BL2:S") and undo_lines[16].startswith("UNDONE "), undo_lines
assert undo_lines[17] == "SAVE BL2:S000" and undo_lines[18].startswith("UNDONE "), undo_lines
assert undo_lines[19] == "SAVE BL2:P000" and undo_lines[21] == "No action to undo.", undo_lines
print("ID_BRASS_UNDO_OK")

commands = ("journal", "save", "undo", "take lantern", "journal", "save", "undo", "journal",
            "restore BL1:V1011", "journal", "next", "journal", "restore BL2:P110", "journal",
            "save", "throw line", "journal", "undo", "journal", "save", "quit")
result = subprocess.run([str(native)], input="\n".join(commands) + "\n",
                        check=True, capture_output=True, text=True, timeout=20)
journal = result.stdout.splitlines()
assert len(journal) == len(commands) + 1, journal
assert journal[1] == "JOURNAL 0/3: Find a light (ready); Light the passage (pending); Raise the signal (pending)", journal
assert journal[2] == "SAVE BL1:E0000" and journal[3] == "No action to undo.", journal
assert journal[5].startswith("JOURNAL 1/3: Find a light (done)") and journal[8] == journal[1], journal
assert journal[10].startswith("JOURNAL 3/3:") and "pilot" not in journal[12].split(";")[0], journal
assert journal[12].startswith("JOURNAL 0/3:") and journal[14].endswith("Bring the pilot to safety (ready)"), journal
assert journal[15] == journal[20] == "SAVE BL2:P110", journal
assert journal[17].startswith("JOURNAL 3/3:") and journal[19] == journal[14], journal
print("ID_BRASS_JOURNAL_OK")

flood = ("restore BL2:P110", "next", "throw line", "next", "chapters", "journal", "save",
         "e", "take wheel", "w", "n", "fit wheel", "drain", "save", "undo", "save",
         "restore BL3:P01100", "restore BL3:Q01111", "s", "w", "raise gate", "journal",
         "escort keeper", "save", "next", "restart", "undo", "save", "quit")
result = subprocess.run([str(native)], input="\n".join(flood) + "\n", check=True,
                        capture_output=True, text=True, timeout=20)
watch = result.stdout.splitlines()
assert len(watch) == len(flood) + 1, watch
assert watch[2] == "Finish the harbor rescue first." and watch[4].startswith("FLOODGATE WATCH:"), watch
assert watch[5].startswith("CHAPTER 3/3:") and watch[6].startswith("JOURNAL 0/4:"), watch
assert watch[7] == "SAVE BL3:Q00000", watch
assert watch[14] == "SAVE BL3:P01100" and watch[15].startswith("UNDONE "), watch
assert watch[16] == "SAVE BL3:P01000" and watch[17].startswith("RESTORED "), watch
assert watch[18] == "ERROR invalid checkpoint" and watch[22].endswith("Escort the keeper (ready)"), watch
assert watch[23] == "The keeper crosses safely and thanks you for the watch." and watch[24] == "SAVE BL3:G01111", watch
assert watch[25] == "You finished all three Brass Lantern episodes.", watch
assert watch[26] == watch[4] and watch[27] == "No action to undo." and watch[28] == watch[7], watch
print("ID_BRASS_FLOODGATE_NATIVE_OK")
