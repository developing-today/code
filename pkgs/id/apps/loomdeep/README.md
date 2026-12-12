# Loomdeep

Two halls share an underground machine. Feed your workers, excavate new floors, and change the instructions under a rival's feet.

## First shift

Open **Loomdeep** in ID Launchpad or Midway. The browser starts in a solo expedition. Press **Day** to watch workers A and B run the first and seventh instructions in the Moss row. Tap a cell and change it with **Op +** or **Op −**. Select **Run** to watch until the next spring. **Stop** interrupts a run. Save in the Midway bar before leaving.

Try **Build**, **Keep** and **Raid** to change strategy. Send a whole 12-character program in the command field to replace your plan. For example, try `FMFMBJMGFMPJ`. Read it as two six-cell loops.

- Worker A farms, mines, farms, mines, builds, then jumps back five cells.
- Worker B mines, guards, farms, mines, patches, then jumps back five cells.
- At depth three, worker C starts on the fourth cell. It consumes food too. A second miner can help you afford its building orders.

Both halls fetch instructions from the same pre-day memory. Each worker acts for its own hall regardless of whose code it reads. On reaching slot 12 a worker executes rival slot zero. At 24 it wraps home. A, B and C spend a shared stock in that order. Later writes to the same slot win. The patch takes precedence over all incoming writes for that day. An unaffordable action still moves the worker.

| Code | Effect |
| --- | --- |
| F | Farm 5 food in spring or summer, 3 in autumn, 1 in winter |
| M | Mine 3 ore |
| B | Build a floor for 6 ore each, rising to 9 after three floors |
| G | Spend 3 ore to recover up to 4 HP when hurt |
| S | Spend 2 ore to inflict 1 damage and erase rival slot (current address + 2) modulo 12 |
| C | Spend 1 ore to copy the next live instruction into rival slot (current address + 3) modulo 12 |
| P | Spend 2 ore to restore the planned code and block incoming writes this day |
| J | Move back five cells instead of advancing |
| H | Return to this worker's starting address |
| ? | Skip the next instruction if at least 14 food remains |
| V | Carve the next public works project when its depth and resource requirements are met |
| O | Skip the next instruction if at least 9 ore remains |
| D | Skip the next instruction at full health with intact memory |
| N | Wait one day and advance normally |
| . | A damaged slot costs 2 HP to execute. Only live memory can contain it |

**Works** uses `FMVMBJMGFMPJ`. One farm slot becomes a construction order for permanent projects. Each costs 10 food and 10 ore. At floor 6 a cellar doubles winter harvests. At floor 18 a mill raises ore per mine to 4. At floor 36 pillars absorb one point of every quake. A V that runs before the supplies or depth are available does nothing. Use a mining loop to stockpile ore if construction consumes it too quickly.

Food and ore cap at 48 each. The maximum health is 20. Every even day each worker eats one food. Missing meals cost 2 HP each. Each 12-day season ends with a quake for 2 HP, rising to 5 at winter's end. The two halls settle damage together. Simultaneous collapse is a draw.

**Arena** ends at collapse or after 48 days. Each floor scores 10 points, each HP 2 and each food or ore 1. **Expedition** keeps your supplies and live code through successive years. In solo play new rivals replace fallen ones, cycling through three programs. In a duel the surviving hall wins. Expeditions have a safety limit of 10,000 years, then score like an arena. The simulation advances on explicit orders and subscribed ticks. It does not accrue time while the browser is closed.

## Commands

| Key | Action |
| --- | --- |
| x / z | Step one day / advance up to 12 days |
| r / c | Run until spring / stop or retract a pending order |
| t | Switch arena and expedition before the first day and before a second player joins |
| p | Claim a seat before the first day |
| a / d | Move the editor left / right |
| w / s | Cycle the selected instruction forward / backward |
| b / f / h / g | Install Build / Keep / Raid / Works |
| reset | Start over in solo play or after a duel |

Hotseat play uses the browser's player selector. Choose the mode first. Select P1 and press **Join**, then select P2 and press **Join**. Each player edits their own plan and chooses Day, +12 or Run. The shorter request wins. The first order locks that player's editor until the other side commits or the first retracts. Either player can stop a running clock. Programs and pending orders are visible to both sides.

A complete new plan changes undamaged slots in place. Each damaged slot keeps its previous plan and live instruction until a patch. Other slots remain editable. In the inspector the large letters are live code, the small letters are workers about to execute it, and lowercase letters mark visiting workers. A red slot differs from the plan. If you lose every patch instruction, change a healthy cell to P and keep two ore on hand.

## Hosts and persistence

From `pkgs/id` with the toolchain in `../id-explorer/starter-tools.nix`, run `bash apps/loomdeep/web/build.sh`, `bash apps/loomdeep/program/build.sh` and `bash apps/loomdeep/stdio/build.sh` to produce the three targets. Use `roc test apps/loomdeep/program/main.roc` and `node examples/roc-web-wasm/test/loomdeep.mjs` for the rules and replay tests.

The line host accepts one command per line. Use x or z to advance manually and send tick for each clock pulse when running. Use uppercase for a 12-instruction program. The browser also accepts lowercase programs. Use `records` for the current structured result. The web and ID World hosts expose versioned snapshots. They store both plans, live memory, worker addresses, stock, clock, seats and pending orders. They are bounded local game state, not signed proof of a score.

For network play, host `apps/loomdeep/program/loomdeep.wasm` as an [ID World](../../book/reference/cli-worlds.md) with the players and time.tick capabilities. Give each participant a separate player invitation. Use the same invitation to reconnect to a reserved seat. Send game input through the world input channel. In the join CLI, `/input 70` is p and `/input 78` is x. The public Launchpad player is local. A shared world supplies the ordering and participant IDs for remote play.
