# Roc application libraries

The portable kit provides pure Roc modules for apps that run in more than one
host. Use a single package by itself or compose several in your app core.
A terminal, a browser, a native GUI or a service can supply the inputs. The
app's host still owns I/O, time, permissions and durable storage.

| Package | What to reach for | Modules |
| --- | --- | --- |
| [id-foundation](id-foundation/README.md) | Parse and display exact quantities, compare prices, summarize samples | Decimal, Ratio, Duration, Tokens, Summary |
| [id-interaction](id-interaction/README.md) | Decode a form, navigate controls and reveal a selection in a large list | Form, Validate, Focus, Selection, Page |
| [id-runtime](id-runtime/README.md) | Reject late results, coalesce edits, schedule work, undo changes | Request, Backoff, Debounce, Agenda, History |
| [id-scene](id-scene/README.md) | Convert pointer coordinates, cull tiles and sample animations on a fixed clock | Viewport, Camera, Grid, StepClock, Animation |
| [id-sync](id-sync/README.md) | Track remote events, resume streams, replay writes and resolve edits | LogicalClock, Register, Cursor, Outbox, Reconcile, OrderedLog |
| [id-live](id-live/README.md) | Schedule simulation/snapshots, capture taps, order peer inputs, smooth motion, seed PRNG, and track play vs `next_tick` | Frame, Controls, Sequence, Interpolate, Seed, TickLoop |
| [id-app-kit](id-app-kit/README.md) | Reuse commands, settings schemas, `id.run/v1` envelopes, and results across UI, text, and JSON | Commands, Panel, Settings, RunEnvelope |
| [id-rpg-core](id-rpg-core/README.md) | Health/lives/status, capacity-bounded inventory & equipment, NPCs, quest DAGs, boss/duel/team combat | Health, Inventory, Npc, Quest, Combat |
| [id-economy](id-economy/README.md) | Multi-currency accounts, atomic two-phase escrow trades, auction house with buyout & outbid refunds | Currency, Trade, Auction |
| [id-social](id-social/README.md) | Character/user creation, multi-channel chat & DMs, parties/guilds/lobbies with roles & ready checks | Identity, Chat, Group |
| [id-roguelike](id-roguelike/README.md) | Persistent attempt history, death telemetry & ghosts, meta-progression unlocks, seeded encounters | RunHistory, Progression |
| [id-replay-overlay](id-replay-overlay/README.md) | Simultaneous multi-attempt replay timeline engine, failure markers, speed/scrub/loop playback | Overlay |
| [id-utility-kit](id-utility-kit/README.md) | Shared tool workspace: presets, history ring-buffer, A/B comparison, undo/redo, CSV/MD/JSON/graph export | Workspace |

The core portable packages and the six domain libraries above have no external imports (and [id-sim-sdk](id-sim-sdk/README.md) is likewise `zero-dependency`). The app kit adds the pure
[roc-world](../examples/roc-world/package.roc) helpers and foundation. Existing
specialized packages still cover [simulation data structures & snapshots](id-sim-sdk/README.md), [graph proposals & run/leaderboard claims](id-graph/README.md), [sprites & theme packs](id-sprites/README.md), [layout](id-layout/Layout.roc),
[recurrence](id-calendar-recurrence/package.roc), [QR](id-qr/README.md),
[PDF](id-pdf/README.md), [journal records](id-journal/README.md),
[base encodings](id-encoding/README.md), [hashes](id-hash/README.md),
[JSON text](id-json/README.md) and games.

## Find a function

From `pkgs/id`, use the Python standard-library tool. Search matches package
names, module names, summaries and public signatures in the seven portable
packages. Use `--all` to include other ID packages. The CLI marks these
`source only` and sets `bundled` to false in JSON. Search terms are
case-insensitive. An empty result returns exit code 1, prints a hint to
stderr and leaves a valid empty array on stdout in JSON mode.

```sh
python3 scripts/roc-kit.py list
python3 scripts/roc-kit.py list runtime.History.undo
python3 scripts/roc-kit.py list live.Frame.plan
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

| Target | Output | Host contract |
| --- | --- | --- |
| `web` (default) | One offline HTML file | Embedded WebAssembly and browser runtime with a semantic UI or live canvas |
| `room` (live template) | Multiplayer Worker ZIP | Browser, Iroh, paired windows, offline download and Cloudflare rooms. See [preview instructions](../book/development/app-development.md#package-a-multiplayer-room). |
| `stdio` | Linux x86-64 musl executable | One command per line and plain text results |
| `program` | WebAssembly module | ID world host and its `plaza_*` exports |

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
