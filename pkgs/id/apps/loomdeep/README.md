# Loomdeep

Two halls share an underground machine. Feed your workers, excavate new floors, and change the instructions under a rival's feet.

## Bell Hollow · mining adventure and town building

[Play Bell Hollow](https://id-launchpad.developing-today.workers.dev/try/realms/hollow.html) or [download the offline edition](https://id-launchpad.developing-today.workers.dev/try/hollow.download). One town can explore all three modes. This is a solo game with its own local saves. No programming or account required.

### Your first two trips

1. Start with **Expedition**. Hold **↓ Dig** to gather two stone and one copper. Tap **Return** to bring them home.
2. Spend them on a **Storehouse** for six more spaces in your pack, or speak with Nella and Bram for your first quest rewards. The two choices use the same materials.
3. Pick a resident and ask about their job. **Track this request** points you toward the next missing material while you mine. Return with the supplies, speak to the resident again and choose **Make delivery**. A new request follows each delivery.
4. Use **Cozy** to explore without a clock or damage. Dig down the center to find the first heart. Each heart opens a fresh layer. Save a crystal and two copper to build your bell tower.
5. Try **Rush** for double mine coins. Make it back in 90 seconds. A rescue in Rush or Expedition keeps half of each stack, rounded up. Nothing in your town is at risk.

### Moving through the caves

| Control               | Action                                                     |
| --------------------- | ---------------------------------------------------------- |
| Left or right, A or D | Run, or drill through a wall in your path                  |
| Up or W               | Jump, then hold to use the jet boots                       |
| Down or S             | Mine underfoot                                             |
| Space or Drill        | Mine ahead without walking                                 |
| Tap or drag           | Dig a specific nearby block                                |
| 1 or Pulse            | Clear a pocket of rock, including nearby hot vents         |
| 2 or Flare            | Illuminate the cavern and stun creatures for eight seconds |
| 3 or Tonic            | Restore two health and 35 lamp energy                      |
| Escape or P           | Pause                                                      |
| R or Return           | Bank your haul and leave the mine                          |

Bedrock cannot be mined. Look left or right for gaps in a shelf. Bounce on a creature to earn coins. Glowcaps restore lamp energy. Packed too much stone? Open **Pack** to turn a spare into coins. Excess ore is sold automatically. Inventory in town pays more for rarities. Hearts and coins don’t take up pack space.

### Building a settlement

Choose any lot. Tap a finished building to upgrade it, move it, or swap with another lot. Buildings keep their ranks. The storehouse expands your pack, the clinic increases health and the garden improves lamp capacity. On each return with three materials or a heart, the smithy produces pulses and the inn and bell tower pay extra coins. Most buildings and equipment have three ranks. Keep upgrading the bell tower with the hearts you bring back. The income bonus stops increasing at rank five.

**Workshop** upgrades the drill and jet boots and lets you make supplies. The six plots, stock, gear and resident relationships are shared across modes within one town. **Saves** switches between three towns or downloads a backup. Export on one device and load the file on another. Save files include the current mine. The browser and downloaded versions can have separate storage.

### Implementation and verification

The [Roc town](hollow/main.roc) quotes prices and handles progression, requests, purchases, placement and returning cargo. The [mine](../../../id-explorer/realms/mine-engine.mjs) uses seeded levels, fixed simulation steps and terrain collision. The renderer never advances the simulation. Each save joins the canonical town checkpoint to one active mine, or to the town view between trips. Saves are for personal play and grant no credit in shared realms.

In the Fleet starter shell, use `roc test ../id/apps/loomdeep/hollow/main.roc` and `bash ../id/apps/loomdeep/hollow/build.sh` from `pkgs/id-explorer`. Run `node test/hollow-town.mjs` and `node test/hollow-mine.mjs`. After staging with `build-starter.sh`, run `node test/hollow-saves.mjs` and `node test/realms-browser.mjs` in the Fleet browser shell. The browser checks include the downloaded single-file game with the network disabled.

## Lantern Trail · turn-based expeditions

[Play Lantern Trail](https://id-launchpad.developing-today.workers.dev/try/realms/expedition.html) in a browser. No sign-in or programming knowledge is needed. Every job is a single day, and time only moves when you choose.

1. **Dig down**. A lantern moth appears. Feed it if you want the first entry in your journal, or follow its glow for a bigger supply of ore.
2. Dig twice more to reach the first gate. A third worker joins. Choose one of two destinations. The longer path earns an extra medal.
3. **Mine ore** to pay for more floors, **Grow food** before the pantry runs low, and **Repair** an injured hall. The numbers on each job include food, repairs and quakes. The highlighted job is a suggestion.
4. Try **Plan jobs**. Pick up to six jobs or tap **Suggest jobs**. The preview leaves your saved game untouched. Use **Run plan** to commit or **Cancel plan** to try something else. You can undo the entire decision.

Each gate starts another cave. Moss, crystal, ember, mushroom and frost caves have different advantages. Finish in time for a bonus medal. From cave 3, bring the requested supplies or meet a challenge for another medal. Every gate stays open if you miss a bonus. A rescue restores supplies and ends your streak without taking away your floors, village improvements, medals or collection.

Check **Journal** to see your streak, treasures and the requirements for each village improvement. There are three finds per biome. A set needs one of each of the 15 finds. Duplicates count toward future sets. Keep collecting on the same trail or start a new expedition for a different route.

The game saves on this browser after each decision. The last 24 decisions are undoable until you reload. Use the menu to download a save and load it on another device. Solo saves stay separate from your shared hall and competitive game saves.

### Build a camp

Tap a building in the village to see the cost and outcome of a job. You can back out, send the crew, or add the job to a plan. Open **Camp** to change crew colors on this device.

From cave 2 you can pick one traveling companion per cave without spending a day. Keep your current companion as long as you like.

| Companion           | Bonus                  | When to pick                                |
| ------------------- | ---------------------- | ------------------------------------------- |
| Flick, the moth     | +2 food per Mine       | Mining during a lean winter                 |
| Mica, the mole      | +2 ore per Dig         | Building quickly when ore is scarce         |
| Pip, the salamander | 2 less damage per Dive | Taking the longer route on a tight deadline |

At floor 36 each camp rank costs four spendable medals. Choose garden for more food from farming, forge for more ore from mining, or ward for more healing from repairs. Each rank adds one to that benefit. Split three ranks or specialize. Your journal keeps all medals ever earned.

At three ranks, you can light a beacon. This turns the ranks into a permanent star, gives up to eight food, eight ore and four health, and opens all three choices again. Each of the first five stars adds one floor to future routes. The first also doubles the extra medal for meeting a request. Light more beacons for the supplies, a new camp build and your lifetime star count. Keep your current upgrades for as long as you want.

### How the solo trail works

The [Roc program](trail/main.roc) assigns a short instruction sequence to each job. The same Loomdeep workers, stock, projects and seasons run the shift. The game computes each button's forecast by applying the actual order to an immutable model. The route seed, resources, progression and collection are saved in a compact LT2 checkpoint. The game accepts earlier LT1 saves from the browser and files. The browser handles presentation, optional sound, planning, local saves and file transfer.

With the starter toolchain on Fleet, run `roc test apps/loomdeep/trail/main.roc` and `bash apps/loomdeep/trail/build.sh` in `pkgs/id`. In `pkgs/id-explorer`, run `node test/trail.mjs` for playthrough and reload checks. After the starter build, the browser checks in `test/realms-browser.mjs` cover the solo adventure, classic board and shared world.

## Lantern Vale

Open Realms and choose **Play solo** for a device save. **Enter shared town** uses the signed-in hall you’ve claimed in that realm. For a private town, choose **Play with friends**, start or resume a map, invite friends to halls 2–4 and choose **Enter party town**. The host saves the whole party. Only give a seat to someone you trust with that character. Starting a replacement expedition replaces its town too.

Drag on the map to steer and pull farther to run. Walk with WASD, arrow keys or the direction pad. Hold Shift or switch on Sprint for speed. Use Outfit to preview and wear a new look. For a timed challenge, pick a course and choose Firefly run. The clock starts on your first step after reaching camp. Follow the gold rings and beat your personal best on this device. The river course opens with the bridge.

Mira, Pip and Orin have personal stories alongside their village jobs. Choose a question, gather at two clues in order and come back to choose how the story ends. The choice affects your gifts at dawn. A favorite gift once per day and a finished village job help build five hearts of trust. Open Quests for clues.

The Town guide shows six building sites. Choose a sawmill, tea house, mint grove or slate yard. A founder starts the frame with one timber. Other players can help complete and upgrade it. The founder chooses the pennant, and every resident gets a daily shift. In Players you can ask for supplies or fulfill a neighbor’s request.

Tap a landmark to walk there or use the Atlas. Press E beside a character to talk. Mira needs timber and mint. Feed the remaining mint to Bramble, then collect timber and slate to build the first bridge. The fire restores energy and refreshes the day’s gathering spots and Pip’s orders for your character. The workshop unlocks equipment, the bazaar holds items for trade, and Players lets you send a gift. Read the waystones and keep their signs in order to open the sanctuary seal.

All three modes use the same rules and keep separate progress. Movement is computed on the device. Other players see your last interaction site, level, outfit and open request. Each explorer receives their own bag and friendship details. In a private town, players also share live positions and messages through the host. Private chat history clears on leaving the town. Position updates coalesce within a 125 ms window and idle markers expire after eight seconds without a refresh. The server or private host checks commands, prerequisites, district gates and inventory, with no per-step distance or speed enforcement. In public play the client refreshes a visible town every six seconds. Conflicting orders require a new choice. In private play the expedition’s local or Iroh connection carries town updates. An invite grants control of that seat, including previously saved gifts.

On Fleet, run `node --test test/vale-*.test.mjs` in `pkgs/id-explorer`. After staging the starter, use `node test/vale-cloud.mjs`, `node test/realms-browser.mjs`, and `node --experimental-transform-types test/vale-browser.mjs` both with and without `--iroh`. Set `VALE_DEEP=1 VALE_STORY=1` for avatar and steering checks, story persistence, cooperative plots, solo combat and market coverage, presence and two-way chat. The Cloudflare storage test uses an isolated database. The Internet test uses actual relays and two browser contexts.

## Realms

[Play with friends](https://id-launchpad.developing-today.workers.dev/try/realms/?world=17&party=1) opens a private lobby on the same map terrain as a public world. The two games have independent histories. Up to four players can play together without a Launchpad account.

1. Pick 4, 16, 64, 256 or 512 halls and start a new expedition. The first four halls are reserved for people. Other crews run Roc programs, travel in small groups, signal and pledge supplies. Tap a party card to inspect or follow a friend and see their latest signal.
2. For a friend on another device, select an empty hall, choose **Iroh · Internet** and tap **Invite friend**. Send the link privately. The first player to join takes that hall. A local tab invitation works only in another tab of the same browser profile.
3. Use **Next day**, **+12 days** or **Run**. Time pauses when the host hides the tab. Guests can change only their own orders. They receive a bounded LR2 checkpoint at join and replay the host's sequence of accepted moves, checking state after every event. A changed or missing event ends that connection. To reconnect, reserve the same seat again and share a fresh link.
4. The host keeps one browser save per map. Starting over asks before replacing it. Guests do not get an automatic local save. If the host leaves, resume on the same device and re-invite friends. The browser version uses Iroh's relay transport. It never silently switches to the public server or a local channel.

Both modes have rotating landmarks on the map. **Scout** starts near hall 1. Preview the route, confirm Set course, then raise **Rally here** within 64 steps. **Exchange** needs two crews with complementary supply signals. **Council** needs two guildmates and a shared plan signal. Progress reflects the current crews and signals. Landmarks move every 96 days.

Run `node test/party-engine.mjs` and `node --test test/journeys.test.mjs` in `pkgs/id-explorer` on Fleet after staging the realm. For the four-tab session, run `node --experimental-transform-types test/party-browser.mjs` with Playwright Chromium. Run the same command with `--iroh` for two independent browser profiles using actual relays. Set `PARTY_FULL=1` to connect all four profiles. `PARTY_BROWSER=firefox` or `PARTY_BROWSER=webkit` selects another browser. A failed relay is a failed Internet test.

### Public worlds

[Open the public map](https://id-launchpad.developing-today.workers.dev/try/realms/). Pick one of 64 realms and share its link. Anyone can watch. Sign in with a Launchpad passkey or your existing ID to claim one of 512 permanent halls in that realm. Use the same ID when returning from a different device. Positions, programs, resources, orders in effect and seat numbers are public. The game feed omits account IDs.

The first hall starts the clock. A day lasts five minutes, a season an hour and a year four hours. You can leave at any time. If everyone leaves, the server processes the elapsed days in batches on the next visit. Keep the map open during catch-up. Orders resume when the clock reaches the present. There is no arena deadline or unanimous ready check.

- Tap a play style to change the whole crew’s priorities. Start with **Build** or install **Works** for lasting infrastructure. Every floor and successful aid delivery advances the realm's shared milestone. Every 1,000 points begins another era. The chronicle keeps the latest 12 milestones. A collapse resets your plan, stores, course and link. Ownership, floors, projects and aid credit survive.
- Use **Fit**, zoom and **Locate** to explore a 4096 by 4096 wrapping world. Pick a destination and press **Set course**. Travel moves up to 32 steps per axis after work. Springs and lodes add one food or ore per day. Refuges restore one health at season end.
- **Find nearest hall** highlights the closest neighbor by distance, even across the map seams. It prepares the target for aid or a link. Review it before confirming.
- Try **Give 5 food + 5 ore** once per game day. The other hall must have space and be within 128 steps on each axis. Aid and memory links are independent.
- **Set link** maps addresses 12–23 to the selected hall while in range. Otherwise those addresses read your own code. All crews read the day's starting memory. One in-range link per recipient gets the write port, with priority rotating by seat each day. Only that sender's damage and writes arrive. Patch protects memory as in solo play.

### Work with neighbors

- Open the directory to search a hall number, sort by distance or filter by guild and signal. Use it when halls overlap on the map. Select **Follow** to keep a moving hall centered or **Copy hall link** to invite a friend to that view. The link opens a public inspector, with no account ID or automatic orders. Select another hall to inspect its crew, preview a course or prepare a supply delivery. Copy a neighbor's plan to the editor, tap any of the 12 slots to change it, and install when ready. Editing a draft has no effect on the original hall.
- Pick a crest from eight colors and eight symbols. Raise a signal to ask for help, offer supplies, rally or share a program. It lasts 12 days. Clear it sooner if you like.
- Choose any of eight guilds in your realm. Joining, leaving or changing guilds starts a 12-day wait before the next change. Once a day you can pledge four food and four ore. Pledges stay with the guild where they were made.
- Every sixth pledge delivers up to eight food, eight ore and four health to **each current member**, wherever they are. Level one adds one food every six days. Level two also adds one ore every six days. Level three adds one health every twelve days. Later levels keep the deliveries coming.

### Running the shared host

The [realm program](realm/main.roc) uses the same Roc instruction engine as the smaller game. Each world's Launchpad Durable Object owns a compact LR2 checkpoint, clock and seat roster in a single SQLite row. It calculates terrain from coordinates and follows direct links. It never allocates a 16-million-cell grid or accumulates a per-day event log. The browser polls for the current public view and sends versioned orders. An unchanged poll can return 304. During catch-up a client holding the current viewer tag can receive a small progress response instead of each intermediate map. No client runs the authoritative clock.

Existing LR1 worlds, including [frontiers 17–20](https://id-launchpad.developing-today.workers.dev/try/realms/?world=17), retain their halls and coordinates. The first successful update upgrades their checkpoint and seat versions together. A tab holding an old order may need a refresh. World slots are independent. Capacity describes saved owners, not a measured concurrent connection limit.

Build with `bash apps/loomdeep/realm/build.sh` in the same toolchain as the other hosts. Run `roc test apps/loomdeep/realm/main.roc` and, from `pkgs/id-explorer`, `node test/realms.mjs`. After the starter build, `node test/realms-browser.mjs` exercises the Worker and browser using the same Chromium and Playwright setup as `test/public-browser.mjs`. Use Fleet for builds and tests.

## Classic game · first shift

Open **Loomdeep** in ID Launchpad or Midway. The browser starts in a solo expedition (mode/T before day 1 switches to the 48-day arena duel). Press **Day** to watch workers A and B run the first and seventh instructions in the Moss row. Tap a cell and change it with **Op +** or **Op −**. Select **Run** to watch until the next spring. **Stop** interrupts a run. Save in the Midway bar before leaving.

Try **Build**, **Keep** and **Raid** to change strategy. Send a whole 12-character program in the command field to replace your plan. For example, try `FMFMBJMGFMPJ`. Read it as two six-cell loops.

- Worker A farms, mines, farms, mines, builds, then jumps back five cells.
- Worker B mines, guards, farms, mines, patches, then jumps back five cells.
- At depth three, worker C starts on the fourth cell. It consumes food too. A second miner can help you afford its building orders.

Both halls fetch instructions from the same pre-day memory. Each worker acts for its own hall regardless of whose code it reads. On reaching slot 12 a worker executes rival slot zero. At 24 it wraps home. A, B and C spend a shared stock in that order. Later writes to the same slot win. The patch takes precedence over all incoming writes for that day. An unaffordable action still moves the worker.

| Code | Effect                                                                                        |
| ---- | --------------------------------------------------------------------------------------------- |
| F    | Farm 5 food in spring or summer, 3 in autumn, 1 in winter                                     |
| M    | Mine 3 ore                                                                                    |
| B    | Build a floor for 6 ore each, rising to 9 after three floors                                  |
| G    | Spend 3 ore to recover up to 4 HP when hurt                                                   |
| S    | Spend 2 ore to inflict 1 damage and erase rival slot (current address + 2) modulo 12          |
| C    | Spend 1 ore to copy the next live instruction into rival slot (current address + 3) modulo 12 |
| P    | Spend 2 ore to restore the planned code and block incoming writes this day                    |
| J    | Move back five cells instead of advancing                                                     |
| H    | Return to this worker's starting address                                                      |
| ?    | Skip the next instruction if at least 14 food remains                                         |
| V    | Carve the next public works project when its depth and resource requirements are met          |
| O    | Skip the next instruction if at least 9 ore remains                                           |
| D    | Skip the next instruction at full health with intact memory                                   |
| N    | Wait one day and advance normally                                                             |
| .    | A damaged slot costs 2 HP to execute. Only live memory can contain it                         |

**Works** is installed by the paid `hint` command (below). One farm slot becomes a construction order for permanent projects. Each costs 10 food and 10 ore. At floor 6 a cellar doubles winter harvests. At floor 18 a mill raises ore per mine to 4. At floor 36 pillars absorb one point of every quake. A V that runs before the supplies or depth are available does nothing. Use a mining loop to stockpile ore if construction consumes it too quickly.

Food and ore cap at 48 each. The maximum health is 20. Every even day each worker eats one food. Missing meals cost 2 HP each. Each 12-day season ends with a quake for 2 HP, rising to 5 at winter's end. The two halls settle damage together. Simultaneous collapse is a draw.

**Arena** ends at collapse or after 48 days. Each floor scores 10 points, each HP 2 and each food or ore 1. **Expedition** keeps your supplies and live code through successive years; in solo play new rivals replace fallen ones, and you win by downing three rivals or completing all three works. In a duel the surviving hall wins. Expeditions end at day 480 (ten years), then score like an arena. A finished match shows a grade (S/A/B/C/D, F for a loss); `next` after a win raises the level, so the next rival starts with more HP and stock, while a loss retries at the same level. Seeds 0-2 are the three original rivals; higher seeds rotate the rival program. The simulation advances on explicit orders and subscribed ticks. It does not accrue time while the browser is closed.

## Commands

| Key           | Action                                                                                                   |
| ------------- | -------------------------------------------------------------------------------------------------------- |
| x / z         | Step one day / advance up to 12 days                                                                     |
| r / c         | Run until spring / stop or retract a pending order                                                       |
| t             | Switch arena and expedition before the first day and before a second player joins                        |
| p             | Claim a seat before the first day                                                                        |
| a / d         | Move the editor left / right                                                                             |
| w / s         | Cycle the selected instruction forward / backward                                                        |
| b / f / h / g | Install Build / Keep / Raid / Works                                                                      |
| hint          | Solo only: install the Works plan, at most twice per campaign, -25 score each (debt survives reset/next) |
| next          | Next rival seed (solo, or after a duel); harder after a win, same level after a loss                     |
| reset         | Replay the same seed/mode/level in solo play or after a duel                                             |

Hotseat play uses the browser's player selector. Choose the mode first. Select P1 and press **Join**, then select P2 and press **Join**. Each player edits their own plan and chooses Day, +12 or Run. The shorter request wins. The first order locks that player's editor until the other side commits or the first retracts. Either player can stop a running clock. Programs and pending orders are visible to both sides.

A complete new plan changes undamaged slots in place. Each damaged slot keeps its previous plan and live instruction until a patch. Other slots remain editable. In the inspector the large letters are live code, the small letters are workers about to execute it, and lowercase letters mark visiting workers. A red slot differs from the plan. If you lose every patch instruction, change a healthy cell to P and keep two ore on hand.

## Local replay

Start the game with the unsigned seed `18446744073709551615` (`18446744073709551615n` in JavaScript) for the seed-zero opening driven by participant commands. This preset requests no subscriptions and ignores host events. The game keeps this preset across resets, rematches and save restores. Seed zero itself retains the ordinary subscriptions.

Use `day` or `season` to advance manually. In this preset, `run` advances to the next year boundary or the end of play in at most 48 steps, without a clock. Local saves begin with `LL|`. Ordinary saves keep `L1|`.

## Hosts and persistence

From `pkgs/id` with the toolchain in `../id-explorer/starter-tools.nix`, run `bash apps/loomdeep/web/build.sh` (`roc-web-wasm`, `web/loomdeep-web.wasm`), `bash apps/loomdeep/program/build.sh` (`roc-world`), and `bash apps/loomdeep/stdio/build.sh` (`roc-stdio`) to produce the three platforms declared in `app.toml` (`default_surface = "text"`, `line_mode = true`, `purity = "impure"`, `permissions = ["players", "time.tick"]`). Use `roc test apps/loomdeep/game/main.roc` and `node examples/roc-web-wasm/test/loomdeep.mjs` for the rules and replay tests.

The line host accepts one command per line. Use x or z to advance manually and send tick for each clock pulse when running. Use uppercase for a 12-instruction program. The browser also accepts lowercase programs. Use `records` for the current structured result. The web and ID World hosts expose versioned snapshots. They store both plans, live memory, worker addresses, stock, clock, seats and pending orders. They are bounded local game state, not signed proof of a score.

For network play, host `apps/loomdeep/program/loomdeep.wasm` as an [ID World](../../book/reference/cli-worlds.md) with the players and time.tick capabilities. Give each participant a separate player invitation. Use the same invitation to reconnect to a reserved seat. Send game input through the world input channel. In the join CLI, `/input 70` is p and `/input 78` is x. The public Launchpad player is local. A shared world supplies the ordering and participant IDs for remote play.

## Host ABI & Platform Contracts

Declared in `pkgs/id/apps/loomdeep/app.toml` and verified against `game/Game.roc` and the host adapters (see the [`roc-world` ABI](../../examples/roc-world/ABI.md) and [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md)):

- **Manifest & Routing:** `id = "loomdeep"`, `name = "Loomdeep"`, `version = "0.1.0"`, `primary_genre = "roguelike"`, `genres = ["roguelike", "adventure"]`, `[program]` `kind = "roc-world"` (`source = "program/"`), `[interfaces.web]` `mode = "adapter"` (`route = "/loomdeep"`), `wasm_bundle = "web/loomdeep-web.wasm"`.
- **Supported Platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio` (`default_surface = "text"`, `line_mode = true`).
- **Purity and permissions** — `purity = "impure"` and `permissions = ["players", "time.tick"]` cover the default session. It subscribes to `players` and adds `time.tick:1000` during automatic play.
- **Adapter Bindings:** `program/main.roc` and `web/main.roc` export `program = Game.program`; `stdio/main.roc` wraps `Game.program` in a custom line-oriented `program = { init, update, view }`.

Build and test commands (from repository root):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/loomdeep/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/loomdeep/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/loomdeep/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/loomdeep/stdio/build.sh
```

## Arcade controls (core game)

Commands are case- and bracket-insensitive (`[Day]`, `DAY` and `day` are the same; a 12-letter plan may be typed in either case), and extra words are refused with a `NOTICE` explaining why - nothing is silently ignored, and every refusal (locked mode/join/editor, hint cap, game over, malformed save) says so. The view shows a `GOAL` line, live Moss/Iris scores (Moss net of hint debt), DANGER warnings (low HP/food, quake tomorrow), the grade on completion, and a state-aware `Buttons:` row whose labels are exactly the commands that work when typed (for example `Buttons: day | season | run | left | right | up | down | builder | keeper | raider | hint | mode | join | next | reset` at the start of a solo game; only `next | reset` once the match is over). `reset` and `next` preserve mode, level and hint debt.
