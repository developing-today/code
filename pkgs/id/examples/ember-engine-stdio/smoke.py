"""Run a complete Ember Engine workshop practice session."""
# Subprocess stdin/stdout smoke harness for the native `roc-stdio` binary;
# invokes no `roc_init`/`roc_update`/`roc_view` callbacks or Wasm32 guest ABI
# exports directly (see `../roc-stdio/platform.roc`, `../roc-stdio/README.md`,
# and `../roc-world/ABI.md`).
from pathlib import Path
import re
import subprocess
import sys

binary = Path(sys.argv[1]).resolve(strict=True)
commands = ("kiln", "bellows", "gather", "gather", "kiln", "fuel", "gather", "gather",
            "fuel", "work", "bellows") + ("gather",) * 4 + ("fuel", "fuel", "shift",
            "gather", "gather", "fuel", "shift", "restart", "quit")
def play(commands):
    run = subprocess.run([str(binary)], input="\n".join(commands) + "\n",
                     text=True, check=True, capture_output=True, timeout=20)
    frames = [block.splitlines() for block in re.split(r"(?m)(?=^EMBER ENGINE )", run.stdout)
              if block.startswith("EMBER ENGINE ")]
    assert len(frames) == len(commands) + 1 and all(len(f) == 4 for f in frames), frames
    return frames

frames = play(commands)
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

resumed = play(commands[:11] + ("save", "restart", "load EE1:2:3:0:0:4:4:2",
                                "load EE2:2:3:0:0:4:4:2", "load EE1:2:3:0:0:4:3:2",
                                "load EE1:2:3:0:0:4:18446744073709551616:2")
               + commands[11:22] + ("save", "restart", "load EE1:0:12:2:20:24:44:2", "quit"))
assert resumed[12][-1] == "EE1:2:3:0:0:4:4:2", resumed
assert resumed[13] == frames[0], resumed
assert resumed[14][:-1] == frames[11][:-1] and resumed[14][-1] == "LOADED EE1", resumed
assert all(f[:-1] == frames[11][:-1] and f[-1] == "ERROR invalid EE1 checkpoint"
           for f in resumed[15:18]), resumed
assert resumed[18:29] == frames[12:23], resumed
assert resumed[29][-1] == "EE1:0:12:2:20:24:44:2", resumed
assert resumed[30] == frames[0] and resumed[31][:-1] == frames[22][:-1], resumed
assert resumed[32][-1] == "BYE ember-engine", resumed
print("ID_EMBER_ENGINE_CHECKPOINT_OK")

batch = play(("fuel 2", "gather 2", "kiln", "gather 2", "fuel 5", "fuel 2",
              "advance 4", "save", "advance 61", "gather 01", "fuel -1",
              "load EE1:0:10:996:0:0:0:1", "fuel 1", "save", "quit"))
singles = play(("gather", "gather", "kiln", "gather", "gather", "fuel", "fuel", "work", "save", "quit"))
assert batch[1][:-1] == batch[0][:-1] and batch[1][-1] == "NEED more wood for the entire batch", batch
assert batch[5][:-1] == batch[4][:-1] and batch[5][-1] == batch[1][-1], batch
assert batch[6][:-1] == singles[7][:-1] and batch[7] == singles[8], batch
assert batch[8] == singles[9], batch
assert all(f[:-1] == batch[8][:-1] and "ERROR batch count" in f[-1] for f in batch[9:12]), batch
assert batch[13][:-1] == batch[12][:-1] and batch[13][-1] == "NEED fuel storage for the entire batch", batch
assert batch[14][-1] == "EE1:0:10:996:0:0:0:1", batch
print("ID_EMBER_ENGINE_BATCH_OK")

target = play(("smelt 1", "gather 4", "kiln", "fuel 1", "smelt 6", "bellows",
               "fuel 1", "smelt 1", "smelt 1", "save", "smelt 0",
               "load EE1:2:10:4:998:998:998:1", "smelt 3", "save", "quit"))
assert target[1][:-1] == target[0][:-1] and target[1][-1] == "SMELTED 0 in 0 ticks (no kiln)", target
assert target[5][-1] == "SMELTED 4 in 4 ticks (fuel exhausted)", target
assert target[8][-1] == "SMELTED 2 in 1 ticks (target reached)", target
assert target[9][:-1] == target[8][:-1] and target[9][-1] == "SMELTED 0 in 0 ticks (ore exhausted)", target
assert target[10][-1] == "EE1:0:2:3:2:6:5:2" and target[11][:-1] == target[10][:-1], target
assert target[13][-1] == "SMELTED 1 in 1 ticks (ingot storage full)", target
assert target[14][-1] == "EE1:1:10:3:999:999:999:1", target
print("ID_EMBER_ENGINE_SMELT_OK")

preview = play(("forecast 4", "gather 4", "kiln", "fuel", "save",
                "forecast 8", "save", "forecast 00", "advance 8", "save", "quit"))
assert preview[1][:-1] == preview[0][:-1], preview
assert preview[1][-1] == "FORECAST 0 ingots; ore=0 fuel=0 after 4 ticks", preview
assert preview[6][:-1] == preview[5][:-1] and preview[7] == preview[5], preview
assert preview[6][-1] == "FORECAST 4 ingots; ore=2 fuel=0 after 8 ticks", preview
assert preview[8][:-1] == preview[5][:-1] and "ERROR batch count" in preview[8][-1], preview
assert preview[9][0] == "EMBER ENGINE milestone=in-progress ticks=8", preview
assert preview[9][1] == "ore=2 wood=3 fuel=0 ingots=4 total=4", preview
assert preview[10][-1] == "EE1:2:3:0:4:4:8:1", preview
print("ID_EMBER_ENGINE_FORECAST_OK")

undo = play(("undo", "gather 4", "kiln", "fuel", "save", "advance 4", "forecast 1",
             "load invalid", "undo", "save", "undo", "gather", "load EE1:6:3:4:0:0:0:1",
             "undo", "gather", "restart", "undo", "quit"))
assert undo[1][:-1] == undo[0][:-1] and undo[1][-1] == "Nothing to undo.", undo
assert undo[6][0].endswith("ticks=4"), undo
assert undo[9][:-1] == undo[5][:-1] and undo[9][-1] == "UNDID last workshop action", undo
assert undo[10] == undo[5] and undo[11][-1] == "Nothing to undo.", undo
assert undo[14][:-1] == undo[13][:-1] and undo[14][-1] == "Nothing to undo.", undo
assert undo[17][:-1] == undo[0][:-1] and undo[17][-1] == "Nothing to undo.", undo
print("ID_EMBER_ENGINE_UNDO_OK")

orders = play(("orders", "deliver", "load EE1:0:0:0:42:42:42:1", "deliver", "save", "undo",
               "orders", "load EO1/1/EE1:0:0:0:42:42:42:1", "undo", "deliver", "deliver",
               "deliver", "save", "load EO1/3/EE1:0:0:0:36:36:36:1", "orders", "bellows", "save", "quit"))
assert orders[1][-1] == "ORDER Harbor lanterns needs 5 ingots; available=0 merit=0", orders
assert orders[2][:-1] == orders[1][:-1] and orders[2][-1] == "NEED 5 more available ingots", orders
assert orders[4][-1] == "DELIVERED Harbor lanterns; available=37 merit=2", orders
assert orders[5][-1] == "EO1/1/EE1:0:0:0:42:42:42:1", orders
assert orders[6][:-1] == orders[3][:-1] and orders[6][-1] == "UNDID last workshop action", orders
assert orders[7][-1] == "ORDER Harbor lanterns needs 5 ingots; available=42 merit=0", orders
assert orders[8][:-1] == orders[4][:-1] and orders[9][-1] == "Nothing to undo.", orders
assert orders[10][-1] == "DELIVERED Village water pump; available=25 merit=7", orders
assert orders[11][-1] == "DELIVERED Hilltop observatory; available=5 merit=16", orders
assert orders[12][:-1] == orders[11][:-1] and orders[12][-1] == "ALL ORDERS COMPLETE; merit=16", orders
assert orders[13][-1] == "EO1/3/EE1:0:0:0:42:42:42:1", orders
assert orders[14][:-1] == orders[13][:-1] and orders[14][-1] == "ERROR invalid EO1 checkpoint", orders
assert orders[16][2] == "kiln=built bellows=built" and "ingots=1 total=42" in orders[16][1], orders
assert orders[17][-1] == "EO1/3/EE1:0:0:0:38:42:42:2", orders
print("ID_EMBER_ENGINE_ORDERS_OK")
