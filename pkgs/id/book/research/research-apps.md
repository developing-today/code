# Apps: kinds not yet built, a starter library, and fantasy consoles

_Track F of the ID research fan-out ([#18437](https://github.com/developing-today/code/issues/18437)), written 2026-12-03 against `main` at `2f0d59e976` plus the Track A chapter branch. The commissioning prompt is [`doc/2026-12-02T18-50-08Z_design_id-research-fanout-prompt/PROMPT.md`](https://github.com/developing-today/code/blob/main/doc/2026-12-02T18-50-08Z_design_id-research-fanout-prompt/PROMPT.md). Code observations name files under `pkgs/id/` and were read at that revision; nothing here was built or run. Where a statement is an inference rather than a reading, it says so._

> **Status update (2026-12-25, #32083):** Where this historical 2026-12-03 snapshot refers to fantasy consoles as "platform declarations", `#32083` reclassifies all declarations under `pkgs/id/platforms/fantasy-console/` and all 20 Epic `#31813` adapters under `pkgs/id-explorer/platforms/` strictly as **cartridge machine profiles / VM emulator runtimes** (`kind = "cartridge-machine"`, `roc_app_platform = false`). They run their own cartridge, story, or ROM formats rather than ordinary ~8.4 MiB Plaza ABI v1 Roc catalog apps. Actual ID/Roc app execution platform status is gated solely by `#21467` (`id-platform-conformance` / `pkgs/id/crates/id-caps/tests/platform_conformance_kit.rs` and `scripts/platform_conformance_shortfall.py`) with measured catalog majority and explicit exclusion reasons.

## The answer first

ID does not lack apps. `pkgs/id/apps/` already holds roughly forty — games (asteroids, space-invaders, pacifism, chess, checkers, tic-tac-toe, chip8), viewers for other platforms' content (gemini-viewer, gopher-viewer, html-viewer, ssh-viewer, telnet-viewer, instagram, notion, obsidian, phpbb, twitter, jira), tools (sheets, notebook, file-explorer, graph-explorer, mind-map, decks, qr), and social pieces (irc, lounge, sticky-didit, qotd). What ID lacks is the three things this track was commissioned to name:

- **A deliberate starter library.** The apps grew by interest, not by curriculum. IDEA-0452 (Phase 0 gap pass) already states the missing thing: a calculator family, calendars, and a few dozen classic games chosen because each one proves a platform property. Today nothing records which platform property each existing app proves, so a platform change can silently break a property no test names.
- **The outward-facing app kinds.** Almost every existing app manipulates its own state. The kinds the prompt names — apps that live-query the shared graph, create objects and links for others, curate namespaces, moderate, bridge to external systems, and gather for other apps — are the kinds that make ID a platform rather than a collection. Track G named the gatherer and its missing phase record (IDEA-0475); the rest of the outward kinds have no design record yet.
- **A second fantasy console.** The prompt takes Pico-8 as the reference point and IDEA-0453 names TIC-80, WASM-4 and Pyxel. The repo already contains a `chip8` app — an emulator as an app, proving the host side — but no fantasy-console _platform_ declaration exists: no fixed, tiny capability set written down as a platform a world can target. That declaration is the cheapest complete test of Track D's capability-declaration machinery, because the set is small enough to check by hand.

## What exists today, classified

Reading `pkgs/id/apps/` and `pkgs/id/examples/` at this revision, the stock falls into five kinds:

| Kind                   | Examples in tree                                                                                                        | State lives      | Platform property exercised                                                                        |
| ---------------------- | ----------------------------------------------------------------------------------------------------------------------- | ---------------- | -------------------------------------------------------------------------------------------------- |
| Arcade/real-time games | asteroids, space-invaders, pacifism, cells, colony, orbit                                                               | own world        | real-time input, tick loop, rendering rate                                                         |
| Board/card/turn games  | chess, checkers, tic-tac-toe, territory, burrow                                                                         | own world        | turn-taking, shared state, spectators; chess/checkers add weak AI and network multiplayer (#14862) |
| Viewers/bridges        | gemini-viewer, gopher-viewer, html-viewer, ssh-viewer, telnet-viewer, instagram, notion, obsidian, phpbb, twitter, jira | outside ID       | fetch/read of external systems, per-platform rendering of foreign content                          |
| Graph-native tools     | graph-explorer, core-graph, mind-map, notebook, sheets, file-explorer, sticky-didit                                     | the shared graph | reading and writing graph objects, links, per-entity state                                         |
| Social/ambient         | irc, lounge, qotd, recommendations, media-viewer, image-viewer, docs-viewer, layout, default-view, sketch, qr           | mixed            | presence, streams, shared attention                                                                |

Two observations follow. First, the viewers are already bridges in embryo — they read foreign systems — but they are read-mostly and keep no durable graph presence for what they fetched, so nothing else can build on their work. Second, the examples tree (`roc-chat`, `roc-grid`, `roc-counter`, `roc-world`, the `rust-*` set) is a teaching ladder that nobody has written down as one: it is the bottom of Track A's authoring gradient (IDEA-0481) waiting to be named.

## New app kinds: apps that act outside themselves

For each kind: what it does, the capabilities it needs beyond a self-contained app's, and the first concrete instance worth building. Capability language follows Track G: every outward act is an impurity class the level system must show.

### Live-querying apps

An app that subscribes to a graph query and reacts as results change — a dashboard over other worlds' public state, a "who is online and where" board, a market ticker over offers. Needs: a query capability scoped to a declared subgraph (Track C's rule: a query must never become a capability leak — results filtered by what the querier may see), a subscription that survives the app's own restarts via its journal, and rate/interest limits so a popular query cannot fan out unboundedly. First instance: a world-directory board that live-lists worlds whose operators published a listing — which pairs with Track A's registration leasing (IDEA-0476): the board shows leases, so dead worlds age off it by themselves.

### Object- and link-creating apps (curators)

Apps whose output is new graph structure for others: a librarian that files fetched pages as graph objects with provenance, a linker that proposes backlinks between notes, a tag gardener. Needs: create/link capabilities scoped by namespace and object kind, provenance recording as a platform obligation (the journal already records a world's own acts; a curator's acts land in _other_ namespaces, so the record must travel with the object), and quota — creation is the cheapest spam vector there is. First instance: promote one existing viewer (gemini-viewer) into a curator that files what it fetches as citable graph objects, with the fetch capture discipline of Track G (declared source set, IDEA-0473).

### Namespace curators

Apps that maintain names for a community: resolving disputes by published rule, renewing leases, publishing opinion lists ("our community's default chess world is this one"). Needs: namespace administration capabilities distinct from namespace use, and every act journaled and appealable — this is Track A's governance-as-capability (IDEA-0477) in its most concrete form. First instance: a petname/opinion publisher — the app holds a signed list of name→world opinions that clients may subscribe to (Track B's namespace design is the substrate).

### Moderation apps

Apps that watch a world's public surfaces and act within a declared mandate: flagging, rate-limiting, hiding pending review. Needs: read access to a world's public stream, a narrow action set (flag/hide, never delete or impersonate), and a mandate declared in the app's manifest so members can see what watches them. This kind is impossible to retrofit trust into; it must be designed with IDEA-0477/0478. First instance: a flag-and-queue app for one busy world, with all actions visible in that world's journal.

### Bridges

Apps that carry ID content to and from an external system as a peer, not a viewer: posting world events to an external feed, importing replies as graph objects. The viewers prove the read half. Needs: the fetch/post source set declared per app (IDEA-0473), capture lifetimes, and identity mapping (which external account speaks for this app) recorded as operator configuration, never in the app. First instance: promote qotd or irc — irc is already a two-way protocol with a channel model close to ID chat — into a reference bridge.

### Gatherers

Track G defined the shape: an impure shell gathers inputs, a pure core computes, the phase record (IDEA-0475) names the core and the content IDs on both sides. The missing piece this track adds: the first gatherer to build the phase record _for_. Candidate: a research gatherer that fetches a declared set of sources on a schedule, files them as graph objects (the curator kind above) and runs a pure summariser core over the captures. It exercises fetch declarations, captures, curation and the phase record in one app — the natural first Phase 4 build of this family.

### Hand a date from notes to a calendar draft

The [typed selection prototype](https://github.com/developing-today/code/blob/ebeb890bd9e59115687e1338a244384be1e3768d/scripts/typed_handoff.py) for [#22595](https://github.com/developing-today/code/issues/22595) illustrates the bridge between apps that do not know about each other. From a checkout, run `python3 scripts/typed_handoff.py` for a synthetic date-to-calendar check. It prints `typed_handoff self-check ok`; it does not launch the web or terminal app, send a message, or create a real calendar event.

The intended interaction is to select a date, inspect the destination, fields and expiration, then decide whether to open a draft. With two compatible handlers, choose one rather than giving both the selection. With no handler, offer a portable file for explicit review: show the actual fields in the file before writing it, and do not include the unrelated note body. A calendar draft is not a calendar commit. If the recipient declines, keep the source draft and allow a deliberate retry; cancellation or revocation before commit changes no destination. If delivery repeats after commit, show the existing destination result without making another event. An app should not interpret imported text as instructions.

Confirm those outcomes in authorized web and terminal fixtures separately before advertising either integration. The local prototype and its tests explain the interaction, not export privacy or a completed cross-app rollout.

## The starter library as a conformance suite

IDEA-0452's claim is that the library is the conformance suite in disguise. Made concrete: each starter app is chosen because it is the _smallest complete proof_ of one platform property, and the library's catalogue records the pairing, so a platform regression has a named witness. Proposed catalogue — existing apps marked ●, to build marked ○:

**Calculators** (a family, because each member proves a different thing): ○ four-function (pure computation, level 0 — the first memo-cache citizen, IDEA-0474); ○ unit/currency converter (fetch-impure with declared sources and capture lifetimes, IDEA-0473); ○ programmer's calculator (exact integer/bit semantics — Wasm determinism witness, IDEA-0472); ● qr (generation as a pure function of input, already in tree).

**Calendars**: ○ personal calendar (journal-pure state, recurrence rules as pure functions); ○ shared world calendar (multi-writer scheduling, the first honest test of concurrent edits to one object set); ○ countdown/anniversary calendar (time as a declared input class — the level system must show it).

**Classic games**, grouped by the property each proves:

| Property                         | Games                                                                                                                                                                         |
| -------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Turn-taking + shared state       | ● chess, ● checkers, ● tic-tac-toe, ○ go (9×9 first), ○ reversi                                                                                                               |
| Hidden information               | ○ poker (one variant), ○ blackjack, ○ mastermind, ○ battleship — the platform must prove a client cannot read what its capability does not grant; no existing app proves this |
| Real-time input + rendering rate | ● asteroids, ● space-invaders, ● pacifism, ○ snake, ○ breakout, ○ pong                                                                                                        |
| Dice and randomness              | ○ backgammon, ○ yahtzee-style dice, ○ pig — seed and journal must make every roll auditable after the fact                                                                    |
| Cards and decks                  | ○ playing-card substrate, ○ solitaire (single-player completeness proof), ○ war (the smallest two-player card proof)                                                          |
| Spectators and replay            | ○ any one turn game with a spectator mode + journal replay as the replay mechanism (Track G's regeneration)                                                                   |
| Simulation/cellular              | ● cells, ● colony, ● orbit — scale witnesses for Track H                                                                                                                      |

The hidden-information row is the catalogue's most important line: it is the one classic property with _no_ witness in the current tree, and it is a security property, not a gameplay one. A platform that cannot host an honest poker game cannot be trusted with private state in any app.

**Building order** follows the dependency graph, not enthusiasm: four-function calculator and solitaire first (pure, single-player, complete), then the dice family (randomness audit), then hidden information (poker), then the shared calendar (concurrency). Each landed app updates the catalogue row from ○ to ● in the same PR — the catalogue is a living record, per the fan-out's standing rule.

### First witnesses the repository already ships

These are reproducible human checks, not a claim that CI exercises each shell. Start each against a fresh world and record the artifact hash, host revision, adapter, input and observed state. Use the example README for build and launch instructions, or the matching checked-in artifact when testing the shipped guest. Give a newly built artifact its own hash in the record rather than treating it as the shipped binary.

| Witness                                                                                                     | Send or inspect                                                                                  | Passing observation                                                                                                                                    | Does not establish                                                                 |
| ----------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------- |
| [Plain-text counter](https://github.com/developing-today/code/tree/main/pkgs/id/examples/roc-text-counter)  | Read the initial view, send `inc` once, then send an unrelated string.                           | The view changes from `count=0` to `count=1` and stays there. Published records contain count 1.                                                       | Structured screen support, remote media, or input on every adapter.                |
| [Structured screen counter](https://github.com/developing-today/code/tree/main/pkgs/id/examples/roc-screen) | Open the same world in the terminal and browser, then send `+` once.                             | Each native presenter shows a counter in a bordered grid and displays the increment. Compare the title and count rather than ANSI bytes and DOM nodes. | An identical rendering, a plain-text fallback, or support for other surface kinds. |
| [Bounded byte grid](https://github.com/developing-today/code/tree/main/pkgs/id/examples/roc-grid)           | Read the initial grid report; send `set` once and inspect the centre and the out-of-bounds read. | The centre is `A`, untouched cells fall from 12 to 11, and the out-of-bounds read still returns its fallback.                                          | Concurrent edits, allocation limits, or arbitrary grid dimensions.                 |

Run the plain-text and structured witnesses separately: passing one does not imply that the other presentation path works. For a starter walkthrough see [App development](../development/app-development.md). The next acceptance slice can turn these receipts into fixture-driven checks where an adapter already has a harness; HTTP and Gemini are not counted as passing without their own receipts.

## Fantasy consoles and emulators

> **Taxonomy clarification (2026-12-25, #32083):** The historical proposal below uses the word "platform" loosely for fixed-capability consoles. In the current codebase, every declaration under `pkgs/id/platforms/fantasy-console/` is classified as `kind = "cartridge-machine"` with `roc_app_platform = false` and explicit `[compatibility]` scope. None of them is an ID/Roc app execution platform unless it passes `#21467` (`id-platform-conformance`) over a measured majority of ordinary eligible catalog apps.

A fantasy console is a fixed-capability cartridge machine with a tiny, fixed capability set — which makes it a compact test of the declaration machinery: if ID cannot state Pico-8's contract exactly, the declaration format is not done.

- **CHIP-8 as an app** (● in tree): proves ID can _host_ an emulator. Its capability footprint is the interesting datum — a CHIP-8 interpreter needs a framebuffer, a keypad, a timer and a beeper, and nothing else; it is a level-shaped app by construction.
- **Pico-8** (the prompt's reference point): a fixed 128×128 display, 16 colours, cartridge-as-program with a size cap, Lua scripting. As an ID platform declaration it is a small component set plus tight resource caps — and its cartridge culture (programs shared as images) maps onto ID bundles with lineage.
- **TIC-80**: the open counterpart — multiple scripting languages, a built-in editor suite (code, sprite, map, sound) that is itself the authoring gradient in miniature. The lesson is the editors: a console whose tools ship inside it recruits authors (Track A, IDEA-0481).
- **WASM-4**: four players by design, netplay via rollback, a Wasm cartridge format — the closest existing relative to ID's own Wasm worlds, and the natural first _platform_ declaration to write, because its spec is short and public.
- **Pyxel**: a Python-facing console; its value to ID is the authoring surface (a mainstream language as the on-ramp), not the runtime.

Proposal: write the WASM-4 contract as ID's first fantasy-console platform declaration (fixed components, fixed caps, four-player input), and run the existing chip8 app _under a declared CHIP-8 platform contract_ as the second. Two declarations, both checkable by hand, exercise Track D's required/optional capability expressions harder than any synthetic example. Full retro emulators (a general NES-class target) are explicitly _not_ proposed: their capability surface is a computer, not a console, and they test nothing about declaration.

## Reflection: what a routine user would want next

- **After 3 months**: the starter apps to simply be there and be good — a calculator and a calendar that work everywhere their other apps work, on every platform, unchanged.
- **After 1 year**: outward apps they can trust — a curator or bridge whose mandate and sources are declared before it touches anything of theirs, and whose acts they can inspect.
- **After 2 years**: hidden-information games and shared calendars as ordinary things — proof the platform's privacy and concurrency stories survived contact with the catalogue.
- **After 5 years**: the catalogue as the platform's public promise — a new platform is credible when the whole starter library runs on it, and everyone knows it.

## Ideas for the inventory

Appended to [`idea-inventory.toml`](idea-inventory.toml) as IDEA-0484 to IDEA-0491. IDEA-0452 (starter library) and IDEA-0453 (fantasy consoles) point here.

| ID        | Idea                                                                                                                                                             |
| --------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| IDEA-0484 | Record the starter-library catalogue as a living table pairing each app with the one platform property it proves; a landed app flips its row in the same PR.     |
| IDEA-0485 | Hidden-information games (poker first) as the platform's privacy witness: a client must be unable to read state its capability does not grant.                   |
| IDEA-0486 | Live-query apps: graph subscriptions scoped to a declared subgraph, results filtered by the querier's capabilities, journaled so subscriptions survive restarts. |
| IDEA-0487 | Curator apps: object/link creation scoped by namespace and kind, with provenance that travels with the created object and creation quotas.                       |
| IDEA-0488 | Moderation apps with a declared mandate: flag/hide only, every action journaled in the watched world, mandate visible in the app manifest.                       |
| IDEA-0489 | Promote one viewer (gemini-viewer) to a filing curator and one social app (irc) to a reference bridge, as the first outward-kind exemplars.                      |
| IDEA-0490 | A research gatherer as the first phase-record citizen: declared sources, filed captures, a pure summariser core, per IDEA-0475.                                  |
| IDEA-0491 | Write the WASM-4 contract as ID's first fantasy-console platform declaration, and run chip8 under a declared CHIP-8 contract as the second.                      |

## Candidate issues

Checked against open issues on 2026-12-03: #14862 covers chess/checkers as games (not the catalogue or the hidden-information property); no open issue covers the starter catalogue, outward app kinds, or a fantasy-console platform declaration. Recorded for Phase 2 filing under the track protocol; this lane files none directly so Phase 2 can dedupe across tracks.

1. **The starter-library catalogue** (IDEA-0484, IDEA-0485): publish the catalogue in the book, then build in dependency order — four-function calculator, solitaire, dice family, poker as the privacy witness.
2. **Outward app kinds design** (IDEA-0486 to IDEA-0490): one design issue covering live-query, curator, moderation and bridge capability shapes, with the research gatherer as the named first build.
3. **Fantasy-console platform declarations** (IDEA-0491): WASM-4 first, CHIP-8 second, as Track D declaration-format proofs.
