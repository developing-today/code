# Roc application libraries

The portable kit provides pure Roc modules for apps that run in more than one
host. Use a single package by itself or compose several in your app core.
A terminal, a browser, a native GUI or a service can supply the inputs. The
app's host still owns I/O, time, permissions and durable storage.

| Package                                          | What to reach for                                                                                                              | Modules                                                                                                                                                                                                                                                                                                                                              |
| ------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| [id-foundation](id-foundation/README.md)         | Parse and display exact quantities, compare prices, summarize samples                                                          | Decimal, Ratio, Duration, Tokens, Summary, Clamp, ByteSize, Slug, Percent, Interval, Ascii, JsonString, Sat, Quota, RangeWindow, RateScale, WindowStep, RingIndex, Align, HistogramBucket, Stride, AspectRatio, BitMask, GridCoord, ByteRange, ChunkPlan, FixedPoint, SpanWindow                                                                     |
| [id-interaction](id-interaction/README.md)       | Decode a form, navigate controls and reveal a selection in a large list                                                        | Form, Validate, Focus, Selection, Page, Shortcut, Filter, Toast, Pagination, ScrollAnchor, StepFlow, SplitPane, DragThreshold, LongPress, DoubleTap, SwipeGesture, PinchZoom, HoverDelay, KeyRepeat, CaretClamp, KineticScroll, SnapGrid, ViewportScroll                                                                                             |
| [id-runtime](id-runtime/README.md)               | Reject late results, coalesce edits, schedule work, undo changes                                                               | Request, Backoff, Debounce, Agenda, History, RateLimit, CircuitBreaker, Lease, RetryBudget, Semaphore, SlidingWindow, HealthGate, TimeoutBudget, Cooldown, HeartbeatWatch, HedgeTimer, ConcurrencyCap, DeadLetterCap, WarmupRamp, BatchFlush, IdleTimeout, DrainGate, BulkheadPool, CircuitWindow, EpochBarrier                                      |
| [id-scene](id-scene/README.md)                   | Convert pointer coordinates, cull tiles, sample animations on a fixed clock and compute deterministic spring easing            | Viewport, Camera, Grid, StepClock, Animation, SpringEase                                                                                                                                                                                                                                                                                             |
| [id-sync](id-sync/README.md)                     | Track remote events, resume streams, replay writes and resolve edits                                                           | LogicalClock, Register, Cursor, Outbox, Reconcile, OrderedLog, Watermark, Snapshot, VectorClock, ConflictPolicy, DeltaBatch, Tombstone, LeaseClock, Backpressure, RetryWindow, BatchCursor, CheckpointWindow, CompactionPlan, QuorumVote, EpochFence, ReplicaLag, AckTracker, ChunkProgress, DeliveryWindow, CausalWindow, CreditFlow, FrontierClock |
| [id-live](id-live/README.md)                     | Schedule simulation/snapshots, capture taps, order peer inputs, smooth motion, seed PRNG, and track play vs `next_tick`        | Controls, Frame, Sequence, Interpolate, Seed, TickLoop, FrameBudget                                                                                                                                                                                                                                                                                  |
| [id-app-kit](id-app-kit/README.md)               | Reuse commands, settings schemas, `id.run/v1` envelopes, and results across UI, text, and JSON                                 | Campaign, Commands, Panel, Settings, RunEnvelope                                                                                                                                                                                                                                                                                                     |
| [id-rpg-core](id-rpg-core/README.md)             | Health/lives/status, capacity-bounded inventory & equipment, NPCs, quest DAGs, boss/duel/team combat                           | Health, Inventory, Npc, Quest, Combat                                                                                                                                                                                                                                                                                                                |
| [id-economy](id-economy/README.md)               | Multi-currency accounts, atomic two-phase escrow trades, auction house with buyout & outbid refunds                            | Currency, Trade, Auction                                                                                                                                                                                                                                                                                                                             |
| [id-social](id-social/README.md)                 | Character/user creation, multi-channel chat & DMs, parties/guilds/lobbies with roles & ready checks                            | Identity, Chat, Group                                                                                                                                                                                                                                                                                                                                |
| [id-roguelike](id-roguelike/README.md)           | Persistent attempt history, death telemetry & ghosts, meta-progression unlocks, seeded encounters                              | RunHistory, Progression                                                                                                                                                                                                                                                                                                                              |
| [id-replay-overlay](id-replay-overlay/README.md) | Simultaneous multi-attempt replay timeline engine, failure markers, speed/scrub/loop playback                                  | Overlay                                                                                                                                                                                                                                                                                                                                              |
| [id-utility-kit](id-utility-kit/README.md)       | Shared tool workspace: presets, history ring-buffer, A/B comparison, undo/redo, CSV/MD/JSON/graph export, shared text commands | Workspace, WorkspaceCommands, WorkspaceLine, WorkspaceModes, WorkspaceView                                                                                                                                                                                                                                                                           |

The core portable packages and the six domain libraries above have no external imports, except that a kit package may import [id-foundation](id-foundation/README.md), the kit's own zero-dependency base, instead of copying its byte, JSON-string and saturating-integer primitives (#32030). Their closure therefore still has no external import (and [id-sim-sdk](id-sim-sdk/README.md) is likewise `zero-dependency`). The app kit adds the pure
[roc-world](../examples/roc-world/package.roc) helpers and foundation. Existing
specialized packages still cover [simulation data structures & snapshots](id-sim-sdk/README.md), [graph proposals & run/leaderboard claims](id-graph/README.md), [sprites & theme packs](id-sprites/README.md), [layout](id-layout/Layout.roc),
[recurrence](id-calendar-recurrence/package.roc), [QR](id-qr/README.md),
[PDF](id-pdf/README.md), [journal records](id-journal/README.md),
[base encodings](id-encoding/README.md), [hashes](id-hash/README.md),
[JSON text](id-json/README.md) and games.

## Additional specialized and game-rule packages

The repository currently ships **78** pure Roc packages under `pkgs/id/packages/`. Beyond the 13 core/domain kits and 11 specialized packages linked above, the following 54 packages are available in the tree (searchable with `python3 scripts/roc-kit.py list --all`):

| Package                                                          | Exported modules                                                                                                       | Summary                                                                                                                                                     |
| ---------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------- |
| [id-app-primitives](id-app-primitives/README.md)                 | `Primitives`                                                                                                           | Shared internal/platform primitives: legacy alias mapping, canonical `id.<app>/v1:<kind>:<id>` URIs, `hash_seed`, slug normalization, and safe `[[ref]]` extraction.                                                                                      |
| [id-archivists-conspiracy](id-archivists-conspiracy/README.md)   | `Case`, `Notebook`, `Seal`, `SealNotebook`, `Bell`, `BellNotebook`                                                     | A pure first case for a fictional deduction game. The investigator reads                                                                                    |
| [id-auction-view](id-auction-view/README.md)                     | `BidTable`                                                                                                             | Project an authoritative game snapshot into a bounded page of bids.                                                                                         |
| [id-audio-mml](id-audio-mml/README.md)                           | `Track`, `Tempo`, `Source`, `Midi`, `TempoMap`, `Arrangement`                                                          | `Track.lower` turns an already-normalized monophonic note/rest sequence                                                                                     |
| [id-axiom-rules](id-axiom-rules/README.md)                       | `WordRules`, `Arena`, `Motion`, `WordBoard`                                                                            | `WordRules.scan` extracts positive noun–IS–property rules from a typed                                                                                      |
| [id-bastion-turn](id-bastion-turn/README.md)                     | `Bastion`                                                                                                              | A turn-based flood rescue puzzle on three 4-by-4 maps. Forecasts show which                                                                                 |
| [id-brass-lantern](id-brass-lantern/README.md)                   | `Episode`, `Checkpoint`, `Harbor`, `Floodgate`, `FloodgateCheckpoint`                                                  | An original three-room interactive-fiction episode. Restore a harbor                                                                                        |
| [id-brick-breaker](id-brick-breaker/package.roc)                 | `Breaker`, `BreakerText`                                                                                               | Pure Roc package (`id-brick-breaker/package.roc`).                                                                                                          |
| [id-cage-sudoku](id-cage-sudoku/README.md)                       | `Grid`                                                                                                                 | `Grid.check(side, cages, board)` accepts row-major 4×4 (2×2 boxes) or 9×9                                                                                   |
| [id-calculator](id-calculator/README.md)                         | `Arithmetic`, `Input`, `Presentation`, `Fields`, `TextEntry`                                                           | A shared integer calculator for adapters that need consistent parsing, results, and error messages.                                                         |
| [id-cards](id-cards/README.md)                                   | `Cards`                                                                                                                | Pure 52-card deck helpers for Roc card games. It depends only on                                                                                            |
| [id-catchment](id-catchment/README.md)                           | `Catchment`                                                                                                            | Capture converts area in tenths of square metres, rainfall and excluded                                                                                     |
| [id-chomper-maze](id-chomper-maze/README.md)                     | `Maze`                                                                                                                 | A pure 7×7 turn-based maze chase. Load a flat ASCII map with a closed wall                                                                                  |
| [id-circuits](id-circuits/README.md)                             | `Divider`, `Series`, `Runtime`, `Parallel`                                                                             | `Divider.unloaded(input_mv, upper_r, lower_r)` calculates the ideal unloaded                                                                                |
| [id-codec](id-codec/README.md)                                   | `Rle`, `Varint`, `FrameDelta`, `ByteHeader`, `Checksum`                                                                | `Rle.encode(bytes, max_bytes)` coalesces consecutive identical bytes into                                                                                   |
| [id-color](id-color/README.md)                                   | `Contrast`, `PaletteScale`                                                                                             | `Contrast.evaluate(foreground, background)` returns contrast for two opaque                                                                                 |
| [id-currency-quote](id-currency-quote/package.roc)               | `Quote`                                                                                                                | Pure Roc package (`id-currency-quote/package.roc`).                                                                                                         |
| [id-daily-lexicon](id-daily-lexicon/README.md)                   | `Daily`                                                                                                                | `Daily.start(day)` creates a six-guess local daily puzzle. Use a nonnegative                                                                                |
| [id-dice-scorecard](id-dice-scorecard/README.md)                 | `Scorecard`, `Turns`, `TurnsText`                                                                                      | This pure Roc package provides a seeded, non-monetary five-dice game.                                                                                       |
| [id-directional-input](id-directional-input/README.md)           | `DirectionInput`, `Contacts`                                                                                           | Pure arbitration for a keyboard, controller D-pad, and on-screen controls.                                                                                  |
| [id-dragon-inn](id-dragon-inn/README.md)                         | `Inn`                                                                                                                  | Use the three turns in each fictional day to forage supplies, brew a                                                                                        |
| [id-ember-contracts](id-ember-contracts/README.md)               | `Orders`                                                                                                               | This pure package advances a workshop through lanterns, a water pump,                                                                                       |
| [id-ember-engine](id-ember-engine/README.md)                     | `Engine`                                                                                                               | Gather ore and wood, then build the kiln for six ore and four wood.                                                                                         |
| [id-feed-reader](id-feed-reader/README.md)                       | `App`                                                                                                                  | This pure Roc package normalizes a small RSS 2.0 and Atom subset: feed                                                                                      |
| [id-finance](id-finance/README.md)                               | `UnitPrice`                                                                                                            | Use `UnitPrice.compare(left, right)` to compare package prices without                                                                                      |
| [id-go9](id-go9/package.roc)                                     | `Go9`, `GoText`, `Transcript`                                                                                          | Pure Roc package (`id-go9/package.roc`).                                                                                                                    |
| [id-hidden-view](id-hidden-view/README.md)                       | `HiddenView`                                                                                                           | Use `HiddenView.own_only` for games where players may only see their own hand,                                                                              |
| [id-issue-board-api](id-issue-board-api/README.md)               | `IssueBoardApi`                                                                                                        | Public cross-app contract for `issue-board` (legacy `jira`): issue/board URIs, status parsing, and `AutoHints` builders.                                    |
| [id-lexicon-ledger](id-lexicon-ledger/README.md)                 | `Ledger`                                                                                                               | Read four environmental observations and map four marks to the words in                                                                                     |
| [id-mastermind](id-mastermind/package.roc)                       | `Mastermind`                                                                                                           | Pure Roc package (`id-mastermind/package.roc`).                                                                                                             |
| [id-midway-kit](id-midway-kit/README.md)                         | `Tape`, `Record`, `Inspect`, `CommandLog`, `HistorySave`                                                               | Save a seeded game as a key tape, a command log or a hashed history and restore it by replaying, render its completion record, and drive its stdio adapter. |
| [id-odds](id-odds/README.md)                                     | `DiceSum`, `WeightedTable`                                                                                             | `DiceSum.distribution(dice, sides)` counts the possible sums of up to                                                                                       |
| [id-orb-merge](id-orb-merge/README.md)                           | `Contact`, `Drop`, `Game`                                                                                              | `Contact.resolve(orbs)` handles one contact after a host has moved orbs.                                                                                    |
| [id-layout](id-layout/README.md)                                 | `Layout`, `FlexTrack`                                                                                                  | Recursive slot geometry and weighted track allocation with gaps.                                                                                            |
| [id-pathfinding](id-pathfinding/README.md)                       | `GridPath`, `Heuristic`                                                                                                | `GridPath.shortest(bounds, start, goal, max_visited, walkable)` returns a                                                                                   |
| [id-pig](id-pig/package.roc)                                     | `Pig`, `PigText`                                                                                                       | Pure Roc package (`id-pig/package.roc`).                                                                                                                    |
| [id-pong](id-pong/package.roc)                                   | `Pong`, `PongText`                                                                                                     | Pure Roc package (`id-pong/package.roc`).                                                                                                                   |
| [id-portions](id-portions/package.roc)                           | `Portions`                                                                                                             | Pure Roc package (`id-portions/package.roc`).                                                                                                               |
| [id-prism-match](id-prism-match/README.md)                       | `Runs`, `Turn`, `Cascade`, `Refill`, `Round`, `Hint`, `Shuffle`, `Checkpoint`                                          | `Runs.matched` finds simultaneous horizontal and vertical runs of at least                                                                                  |
| [id-productivity-api](id-productivity-api/README.md)             | `ProductivityApi`                                                                                                      | Unified cross-app contract for `contacts`, `bookmarks`, `checklist`, `timers`, and `cal-personal`.                                                          |
| [id-programmer-calculator](id-programmer-calculator/package.roc) | `Word32`, `Radix`, `WordExpr`                                                                                          | Pure Roc package (`id-programmer-calculator/package.roc`).                                                                                                  |
| [id-qotd-api](id-qotd-api/README.md)                             | `QotdApi`                                                                                                              | Public cross-app contract for `qotd`: deterministic daily index, canonical URIs, `@ref` directives, and `AutoHints` builders.                               |
| [id-ratio-recipe](id-ratio-recipe/README.md)                     | `Batch`, `Stock`                                                                                                       | `Batch.allocate(weights, units)` apportions whole units using the largest                                                                                   |
| [id-reversi](id-reversi/package.roc)                             | `Reversi`, `ReversiText`                                                                                               | Pure Roc package (`id-reversi/package.roc`).                                                                                                                |
| [id-rng](id-rng/README.md)                                       | `Rng`                                                                                                                  | Pure deterministic game replay. This package has no dependencies. It                                                                                        |
| [id-schedule](id-schedule/README.md)                             | `Focus`, `WeekWindow`, `RateBucket`, `TimeWindow`                                                                      | A pure, zero-dependency helper for finite focus plans. It reads neither a                                                                                   |
| [id-semver](id-semver/README.md)                                 | `Semver`, `VersionRange`                                                                                               | Pure Roc parsing and precedence for exact [Semantic Versioning 2.0.0](https://semver.org/) strings. Assign the packag...                                    |
| [id-skill-cooldown](id-skill-cooldown/README.md)                 | `Cooldown`, `Roster`                                                                                                   | Give a game ability 1–64 charges and a refill delay of 1–1,000,000                                                                                          |
| [id-snake](id-snake/package.roc)                                 | `Snake`, `SnakeText`, `Transcript`                                                                                     | Pure Roc package (`id-snake/package.roc`).                                                                                                                  |
| [id-social-api](id-social-api/README.md)                         | `SocialApi`                                                                                                            | Unified cross-app contract for `forums`, `microblog`, `irc`, and `photo-feed`.                                                                              |
| [id-solitaire](id-solitaire/README.md)                           | `Deal`, `Stock`, `Game`, `View`, `Checkpoint`, `Command`, `Session`, `Archive`, `Text`, `Hints`                        | A trusted local caller supplies a valid ordered 52-card deal to `Session.start`, then uses `Text.render(Session.shown...                                    |
| [id-spatial](id-spatial/README.md)                               | `GridLine`, `Visibility`, `FieldOfView`, `Fog`, `ChunkCoord`, `RectBounds`                                             | `GridLine.trace(bounds, start, finish, max_cells)` returns a discrete line                                                                                  |
| [id-star-sector](id-star-sector/README.md)                       | `Sector`                                                                                                               | Start at Hub with 30 credits and eight fuel. Compare local quotes, manage                                                                                   |
| [id-starter-witness](id-starter-witness/README.md)               | `Witness`                                                                                                              | One standalone importing Roc package compiles the existing public interfaces together. The thirteen named predicates...                                     |
| [id-tetromino](id-tetromino/README.md)                           | `PieceCells`, `Well`, `Bag`, `Game`, `Replay`, `Score`                                                                 | `PieceCells.cells` returns the four occupied cells of one piece in                                                                                          |
| [id-text-tools](id-text-tools/README.md)                         | `AsciiWords`, `EditSpan`, `LineWrap`                                                                                   | `AsciiWords.split(text, max_bytes)` returns lowercase ASCII words;                                                                                          |
| [id-tower-shift](id-tower-shift/README.md)                       | `Tower`                                                                                                                | Pure zero-dependency disk puzzle rules for three, four, or five disks.                                                                                      |
| [id-transclude](id-transclude/README.md)                         | `Transclude`                                                                                                           | Pure-Roc content transposition and dynamic `@ref(...)` engine with BLAKE3 manifests, `Template` vs `Pinned` modes, and cycle detection.                     |
| [id-ui](id-ui/package.roc)                                       | `EmbedSlot`, `FocusRing`, `Viewport`, `SplitPane`, `FocusTrap`                                                         | Pure Roc package (`id-ui/package.roc`).                                                                                                                     |
| [id-ui-widgets](id-ui-widgets/README.md)                         | `Meter`, `QuestLog`, `Dialogue`, `TurnOrder`, `Composer`, `TradeReview`, `Equipment`, `CharacterCard`, `AuctionTicker` | Meter.project gives game and app renderers a shared resource reading                                                                                        |
| [id-unit-converter](id-unit-converter/README.md)                 | `Conversion`, `ConversionText`                                                                                         | Convert values without routing exact rational results through floating-point display rounding.                                                              |
| [id-vault-api](id-vault-api/README.md)                           | `VaultApi`                                                                                                             | Public cross-app contract for `vault` (legacy `obsidian`): note URIs, wikilinks, embeds, and `AutoHints` builders.                                          |
| [id-workspace-pages-api](id-workspace-pages-api/README.md)       | `WorkspacePagesApi`                                                                                                    | Public cross-app contract for `workspace-pages` (legacy `notion`): page/block/tree URIs and `AutoHints` builders.                                           |

## One module per concept

Some concepts landed twice. Reach for the module in the Use column. The
others stay only until nothing imports them (#32030); new code should not
start using them.

| Concept                                     | Use                           | Instead of                                                      |
| ------------------------------------------- | ----------------------------- | --------------------------------------------------------------- |
| Pages over a total count, and a pager bar   | `id-interaction` `Pagination` | `id-foundation` `Pagination` (retired)                          |
| Integer token bucket with an explicit clock | `id-runtime` `RateLimit`      | `id-runtime` and `id-foundation` `TokenBucket` (retired)        |
| Capped exponential retry delays and jitter  | `id-runtime` `Backoff`        | `id-foundation` `BackoffPlan` (retired)                         |
| A usage limit per time window               | `id-runtime` `SlidingWindow`  | `id-foundation` `SlidingQuota` (retired)                        |
| Heartbeat liveness: alive, suspect, dead    | `id-runtime` `HeartbeatWatch` | `id-sync` `PeerHeartbeat` (retired)                             |
| Minimum spacing between actions             | `id-runtime` `Cooldown`       | `id-runtime` `ThrottleGate` (retired)                           |
| Duplicate, next or gap in a sequence        | `id-sync` `Cursor.inspect`    | `id-sync` `SequenceGap` (retired)                               |
| Saturating U64 arithmetic                   | `id-foundation` `Sat`         | `add_sat`/`sub_sat` in `Clamp`, `ByteSize`, …                   |
| Byte reads, whitespace trimming             | `id-foundation` `Ascii`       | private `byte_at`, `is_ws`, `trim_*` copies                     |
| JSON string literals                        | `id-foundation` `JsonString`  | private `quote_json`/`json_quote` copies                        |
| Half-open unsigned spans                    | `id-foundation` `Interval`    | `id-foundation` `Range` (retired; the package guard rejects it) |

Two range types stay on purpose: `Clamp.Bounds` holds closed bounds `[low,
high]` for clamping a value, and `Interval` holds half-open `[start, end)`
spans for slicing and splitting.

Two `SplitPane` modules stay on purpose too, and work together:
`id-interaction` `SplitPane` holds the drag state (the split as basis points
within its min and max bounds), and `id-ui` `SplitPane` turns a total extent
into pane and divider geometry, collapsing to one pane on a narrow viewport.
Import each through its own package alias.

## Find a function

From `pkgs/id`, use the Python standard-library tool. Search matches package
names, module names, summaries and public signatures in the seven portable
packages. Use `--all` to include other ID packages. The CLI marks these
`source only` and sets `bundled` to false in JSON. The shared world modules
every app imports as `lib` (`RocJson`, `RocText`, `RocList`, `Pointer`, `Line`,
`Ui` and the rest of `examples/roc-world/package.roc`) are always listed, under
the package `roc-world`. Search terms are
case-insensitive. An empty result returns exit code 1, prints a hint to
stderr and leaves a valid empty array on stdout in JSON mode.

```sh
python3 scripts/roc-kit.py list
python3 scripts/roc-kit.py list runtime.History.undo
python3 scripts/roc-kit.py list live.Frame.plan
python3 scripts/roc-kit.py list lib.RocJson.get_strings_or
python3 scripts/roc-kit.py list --all Qr.to_svg
python3 scripts/roc-kit.py list --json U64
```

To see one row per package, including the exported module names and existing
external consumer manifests (including the cross-package starter witness), run `python3 -I scripts/roc-kit.py packages`
(or add `--json`). To inspect the 5-host (`web`, `world`, `stdio`, `native`, `android`) compatibility matrix derived from `app.toml` and `app-receipts.toml`, run `python3 -I scripts/roc-kit.py matrix --verify --json`. The import policy reports documented zero-dependency claims;
`unclassified` is not a capability or purity verdict. The presence of a
consumer manifest is a source inventory, not proof of a passing test.

## Check a reusable package's dependency claim

When a pure app core depends on a package documented as zero-dependency, make
that expectation explicit in the Fleet check. From `pkgs/id`:

```sh
python3 -B scripts/roc_package_import_policy.py \
  --require-zero-dependency id-sim-sdk \
  --require-zero-dependency id-runtime
```

The named gate fails if a package is missing, unclassified, or contradicts its
documented claim. Use `--json` to keep the same check in a machine-readable
report. This inspects manifests and imports; it does not prove runtime purity,
grant capabilities, or run the public consumer suites. Treat a later host
adapter's effects as a separate contract.

## Record package conformance

Run this on a Fleet Linux runner from a clean, pushed checkout with pinned Roc,
Python, and Node available (the Explorer starter-tools shell supplies them).
From `pkgs/id`, first generate the ignored sprite gallery from its checked-in
sources. This prepares the Sprite tests without modifying tracked source.
Store the evidence outside the checkout:

```sh
bash packages/id-sprites/ensure-gallery.sh && \
  python3 -B scripts/roc_package_conformance.py record --all-dedicated --format json > "$EVIDENCE" && \
  python3 -B scripts/roc_package_conformance.py check "$EVIDENCE" && \
  python3 -B scripts/roc_package_conformance.py render "$EVIDENCE"
```

Set `EVIDENCE` to an absolute path outside the checkout. A failing witness makes
the capture fail; a package without a dedicated witness remains unverified.
Use repeated `--package NAME` instead of `--all-dedicated` for a smaller check.

## Start an app

```sh
python3 scripts/roc-kit.py new examples/field-notes
python3 scripts/roc-kit.py build examples/field-notes
```

Open `examples/field-notes/dist/field-notes.html` directly. Type a line
into Draft, save it, change it, and use Undo edit and Redo edit. The terminal
equivalents are `set Pick up bread`, `set Buy apples`, `undo` and `redo`.
The browser stores the last accepted draft when local storage is available.
Undo history ends when you close the page. Use Export and Import to move
work between devices or browser profiles. Local file storage support varies
by browser. Backups are unencrypted JSON.

Start with
[the model and update loop](../examples/roc-kit-starter/core/App.roc).
Change the inputs, results and actions together there.

Use `--target web`, `--target stdio`, `--target program` or `--target core`
to limit generation. The default writes all three adapters and the core.
The directory name becomes the app identifier and the parent must exist.
Generated manifests reference this source tree. Moving the app to a different
depth requires updating the relative imports. Generation leaves the app
roster and deployment settings alone.

## Start a live app

```sh
python3 scripts/roc-kit.py new examples/fast-lane --template live
python3 scripts/roc-kit.py build examples/fast-lane
```

Open `examples/fast-lane/dist/fast-lane.html` and choose **Start solo**.
Drag on the river or hold the arrow keys to steer. Dash through rocks
with Space or **Dash**. The simulation advances 25 times per second
even when you release the controls.

The template starts from [Driftline](../examples/roc-kit-live/core/App.roc).
Edit `core/App.roc` for rules, `web/river.mjs` for drawing and `web/live.mjs`
for browser behavior. The generated HTML is self-contained for solo play.
See [live app hosts](../book/development/app-development.md#run-a-live-app)
for multiplayer, native world timers and terminal replay.

## Start a seeded game, a calculator, a board puzzle or a card table

```sh
python3 scripts/roc-kit.py new examples/trail-hunt --template game
python3 scripts/roc-kit.py new examples/tally --template tool
python3 scripts/roc-kit.py new examples/glow-grid --template board
python3 scripts/roc-kit.py new examples/rook-night --template table
```

`--template game` starts from
[Number Hunt](../examples/roc-kit-game/core/App.roc). It is a seeded round
whose save is the seed, the level and the accepted keys, restored by replay
with `Tape.replay`. Its records come from `Record.completion`. In a terminal,
press `+` or `-` to move the guess and `x` to check it, and enter `level 2`
before the first move for a wider range.

`--template tool` starts from the packaged
[Coffee Brew Ratio](../apps/coffee-brew-ratio/core/App.roc) app, renamed. It
already has presets, history, A/B pins, undo and redo, and CSV, Markdown,
JSON and graph export from `id-utility-kit`. Try `brew 30 15`,
`preset save strong`, `pin a` and `export md`. Replace `apply` and `lines`
with your own calculation.

`--template board` starts from the packaged
[Lights Out](../apps/lights-out/game/Game.roc) game, renamed. It is a seeded
5x5 puzzle that every host plays the same way: a click or a touch reads with
`Pointer.read`, and a terminal types `press 2 3`, `par` or `new 7 5`. Its save
is the seed and the move history, restored by replay. Replace the rules and
the view with your own board.

`--template table` starts from
[High Trick](../examples/roc-kit-table/core/App.roc), a four-seat trick game
on `id-cards`, `id-hash` and the `Panel.seated_table` view. Each seat sees
only its own hand, a spectator sees none, and records carry only public
facts. The deal publishes the SHA-256 of the shuffled deck, and the journal
reveals the deck and checks it when the hand ends. Try `play AS`, `cpu`,
`as e` and `new 9`. Its save is the seed, the viewer and the cards played,
restored by replay. Replace the rules, scoring and bidding with your own game.

All four build like any other project, and
[Roc app conventions](../book/reference/roc-app-conventions.md) lists the
kits they use.

## Build and iterate

Use a Linux x86-64 Fleet runner with the [pinned compiler](../nix/roc-version),
Zig, Python 3 and Bash. Each build runs the core tests and builds the required
host. Rebuilding an existing file requires `--replace`. The old output remains
intact if compilation fails. Use `--output` to choose a file in an existing
directory. The default destination is `PROJECT/dist/`.

```sh
python3 scripts/roc-kit.py build examples/field-notes --replace
python3 scripts/roc-kit.py build examples/field-notes --target stdio
printf 'set Pick up bread\nset Buy apples\nundo\n' | examples/field-notes/dist/field-notes
python3 scripts/roc-kit.py build examples/field-notes --target program
python3 scripts/roc-kit.py build apps/bill-split --output bill-split.html
python3 scripts/roc-kit.py build apps/recipe-scaler --output recipe-scaler.html
```

| Target                 | Output                       | Host contract                                                                                                                                                        |
| ---------------------- | ---------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `web` (default)        | One offline HTML file        | Embedded WebAssembly and browser runtime with a semantic UI or live canvas                                                                                           |
| `room` (live template) | Multiplayer Worker ZIP       | Browser, Iroh, paired windows, offline download and Cloudflare rooms. See [preview instructions](../book/development/app-development.md#package-a-multiplayer-room). |
| `stdio`                | Linux x86-64 musl executable | One command per line and plain text results                                                                                                                          |
| `program`              | WebAssembly module           | ID world host and its `plaza_*` exports                                                                                                                              |

The semantic host reads `Panel.editable_records` for a single text input and
uses `Panel.records` for command-based apps. The 14 Everyday utilities get
their labeled forms from [the Explorer field definitions](../../id-explorer/starter/tools.mjs)
when that sibling package is present. A checkout containing only `pkgs/id`
falls back to commands. New apps should choose a distinct app ID to keep
browser saves separate. Browser storage is local to the origin and app.

## Use a different platform

Export a relocatable source bundle. Omit all package options to include the
whole kit. Each package includes a README and an importing test package.
The `app-kit` option pulls in foundation and just the pure world modules it needs.
The bundle includes the compiler tag in `roc-version`. Bring your own platform
and compiler.

```sh
python3 scripts/roc-kit.py bundle portable --package foundation --package id-runtime
```

In `portable/package.roc`, declare local imports.

```roc
package [Example] {
    foundation: "./packages/id-foundation/package.roc",
    runtime: "./packages/id-runtime/package.roc",
}
```

In `portable/Example.roc`, call the public APIs.

```roc
import foundation.Duration
import runtime.History

Example := {}.{}

before = History.start(Duration.format(60), 8)
after = History.push(before, Duration.format(90))
expect History.undo(after).current == "0:01:00"
```

## Verify changes

Use the [pinned compiler](../nix/roc-version) on Fleet. Run
`roc test packages/id-scene/tests/package.roc` for one package, or
`python3 scripts/test_roc_kit.py` for the catalog, CLI failures, generated app
and relocated package consumers. The existing `bash scripts/roc-test.sh` includes
these checks and all fourteen migrated utility cores. After building their web
modules, run `node examples/roc-web-wasm/test/roc-kit.mjs` and
`node examples/roc-web-wasm/test/portions.mjs` to exercise the web ABI.

### Check adapter parity before shipping

From `pkgs/id`, run the starter host smoke test in the same Linux toolchain
with Node.js and Zig:

```sh
bash scripts/roc-kit-hosts-test.sh
```

The test generates Field Notes in a temporary directory and builds all three
adapters. The browser Wasm and ID world module must agree on decoded records
and views and on the exact snapshot after each checked transition, including
Unicode input, rejection and restore. The native executable has a separate
plain-text edit/undo transcript check; it is not expected to emit browser
records or snapshots.

For your own app, build all three targets in one go with
`python3 scripts/roc-kit.py build APP --target all`. Use the same logical
actions on each host and compare the results that host exposes. Include one
invalid input that preserves state and, where supported, a save/reopen case.
Keep the fixture in the app or shared package tests so another host can replay
it. A passing starter smoke test does not exercise your app, Android WebView,
or the hosted room deployment.

Run `python3 scripts/test_roc_kit_catalog.py` for qualified names, source-only
discovery and JSON error behavior. For browser checks, install the `pkgs/id/e2e` Playwright package and
Chromium, then run the app-specific verifier from `pkgs/id/e2e`:

```sh
bun install --frozen-lockfile
bunx playwright install chromium
bash ../apps/stitch-row-counter/verify-browser.sh
```

That verifier builds Field Notes, Bill Split, Recipe Scaler and Stitch & Row
Counter, then runs `scripts/test_roc_kit_web.mjs` on desktop, phone and narrow
dark viewports. Set `ROC_KIT_SCREENSHOTS` to save captures. To check every
form and its restored values, set `ROC_KIT_EVERYDAY` to a directory containing
the 14 built HTML files named by app ID.

Search the source catalogue with `python3 scripts/roc-kit.py list` from
`pkgs/id`. JSON normally retains every signature of each matching module.
For a smaller response that contains only matching signatures, use
`python3 scripts/roc-kit.py list --json --matched-signatures History.undo`.
Module-only lookups still include the full signature list. Use `--all` for
packages outside the portable kit.

## Host ABI & Platform Contract

- **Pure library boundary:** Portable packages under `pkgs/id/packages/` are pure Roc libraries with no external imports beyond `id-foundation` (and `roc-world/package.roc` for `id-app-kit`); they expose no standalone Wasm or native host ABI and declare no runtime capabilities.
- **Downstream host ABIs:** Apps composing these packages compile through the 16-export [Plaza ABI v1](../examples/roc-world/ABI.md) (`plaza_abi_version() -> 1`, `plaza_compiler_dialect_version() -> 1`, `plaza_state_codec_version() -> 1`), the 14-export [`roc-web-wasm` ABI v1](../examples/roc-web-wasm/ABI.md) (`web_abi_version() -> 1`), or the 3-callback native `x64musl` and `arm64musl` stdio platform ([`../examples/roc-stdio/platform.roc`](../examples/roc-stdio/platform.roc)).
- **Capability governance:** Runtime capability negotiation (`wants`) for host-bound apps is governed by [`WANTS_PROTOCOL.md`](../crates/id-caps/WANTS_PROTOCOL.md) and [`ABI.md#capability-protocol`](../examples/roc-world/ABI.md#capability-protocol).

## Scheduled CI Verification

Package contract witnesses under `pkgs/id/packages/` are checked nightly by
`.github/workflows/scripts-test.yml` (`scripts-test`, cron `17 7 * * *` — daily
at 07:17 UTC, plus `workflow_dispatch`; tracked in #17379 and catalogued in
`doc/fleet-schedule-registry.md`). Specifically, the scheduled suite verifies
witness exports such as `sort_hand :` in `pkgs/id/packages/id-cards/Cards.roc`
and `commit_checked_all :` in
`pkgs/id/packages/id-hidden-view/HiddenView.roc`.

## Plaza, Web Wasm, and Stdio ABI Cross-References

Pure Roc packages in `pkgs/id/packages/` remain platform-agnostic; apps that import them compile against one of the pinned host ABIs:

- **Plaza Wasm ABI (`roc-world`):** [`examples/roc-world/ABI.md`](../examples/roc-world/ABI.md) specifies exported linear `memory` and the 16 `plaza_*` host/guest symbols implemented across [`examples/roc-world/host/src/host.zig`](../examples/roc-world/host/src/host.zig), [`examples/roc-world/platform.roc`](../examples/roc-world/platform.roc), and [`crates/id-worlds/src/sandbox.rs`](../crates/id-worlds/src/sandbox.rs).
- **Web Wasm ABI (`roc-web-wasm`):** [`examples/roc-web-wasm/ABI.md`](../examples/roc-web-wasm/ABI.md) specifies exported linear `memory` and the 14 `web_*` exports implemented across [`examples/roc-web-wasm/host/src/host.zig`](../examples/roc-web-wasm/host/src/host.zig) and [`examples/roc-web-wasm/platform.roc`](../examples/roc-web-wasm/platform.roc).
- **Stdio platform (`roc-stdio`):** [`examples/roc-stdio/platform.roc`](../examples/roc-stdio/platform.roc) exposes the 3 pure guest entrypoints (`roc_init`, `roc_update`, `roc_view`).

Related living schedule and handoff contracts: [Fleet Schedule Registry](../../../doc/fleet-schedule-registry.md), [`.github/workflows/scripts-test.yml`](../../../.github/workflows/scripts-test.yml) (`17 7 * * *` / `07:17 UTC` + `workflow_dispatch`), [`.github/workflows/id-check.yml`](../../../.github/workflows/id-check.yml) (`41 8 * * *` / `08:41 UTC` + `workflow_dispatch`), and the [Patch-Series Exchange Contract](../../../doc/living/patch-series-exchange.md) (`r3` flat Drive patch-series handoff).
