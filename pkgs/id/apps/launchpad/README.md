# ID Launchpad

A pure Roc catalog selector for ID Explorer at `/try/store` (served at `/try/store/`).
All eight manifest-declared hosts (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`,
`roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`) run the same selection logic.
The HTML and World adapters expose a semantic document whose actions match
the state, and every view declares a state-aware `Buttons:` row (for example
`Buttons: [Challenge] [Prev] [Next] [Launch] [Help]` on a loaded catalog,
`Buttons: [Hint] [Restart] [Quit] [Help]` mid-round) for default-controls,
text-box and Quake-terminal hosts. Every button label works typed verbatim;
commands and answers are case-insensitive (the vim keys `g`/`G` stay
distinct). Dead or unknown controls answer with a `NOTICE:` line instead of
silence. The terminal adapter prints plain text.

## Host contract

Supply the visible catalog in display order. Send one event per line or per
`WebWasmApp.update(1, event)`. Use literal tabs between fields. Replace tabs
and newlines in display titles with spaces. An event can be up to 4096 bytes.

| Event                        | Effect                                                  |
| ---------------------------- | ------------------------------------------------------- |
| `clear`                      | Forget the catalog and any pending selection.           |
| `add<TAB>id<TAB>title`       | Append a unique listing. The first row starts selected. |
| `select<TAB>id`              | Move to a visible listing by its opaque identifier.     |
| `prev` or `k`, `next` or `j` | Wrap around the visible list.                           |
| `home` or `g`, `end` or `G`  | Jump to the first or last visible listing.              |
| `launch`                     | Request the selected listing on this event.             |

Read `records().selected` for the selected ID or an empty string when no rows exist.
Restoring the ID before replaying the catalog reselects it when it arrives.
Read `records().launch` once after a launch event. The next event clears it.
Hosts must resolve the ID against their current authorized catalog and check
platform compatibility before opening it. The Roc app has no network, file or
process permissions. Standalone stdio prints the request for a host to handle.

### Workspace commands and host outputs

Alongside catalog navigation, `core/App.roc` (39 inline `expect` tests) supports `help`, `catalog` / `back` (return to the catalog view), and the shared `Workspace` commands:

| Command                                                         | Effect                                                                                                                                                   |
| --------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `preset save\|load\|del <name>` / `preset defaults` / `presets` | Save, load, delete, or list selection presets; `preset defaults` loads `sketch` (`id/sketch`), `docs` (`id/docs-viewer`), and `notes` (`id/atlas-notes`) |
| `history` / `history clear`                                     | View or clear recorded catalog selections                                                                                                                |
| `pin a\|b [seq]` / `pin clear` / `compare`                      | Pin selections to slot A/B and compare them                                                                                                              |
| `undo` / `redo`                                                 | Step backward or forward through workspace state                                                                                                         |
| `export csv\|md\|json\|graph`                                   | Export workspace history in CSV, Markdown, JSON, or graph format                                                                                         |

`wants` (`core/App.roc:171-172`, `wants = |_m| "{}"`) returns `"{}"`, and `records()` emits JSON `{ "app_id", "selected", "launch" }`.

### Challenge: Launch Sequence

An additive arcade mode over the catalog's own domain: identify the hidden
listing each round. It needs no loaded catalog — it plays over a built-in
deck of twelve listings, rotated deterministically from the seed (round _r_
targets deck index `(seed % 12 + (r - 1) * 5) % 12`, so rounds never repeat).
Keyboard/text commands always work; the declared buttons send the same words.

| Command            | Effect                                                                                                                                                                                                                                                      |
| ------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `challenge [seed]` | Start (alias `play`); default seed 7. While a game is running it refuses to reset it — use `restart`. Replaying a seed already seen carries 150 pt debt; a new seed is clean.                                                                               |
| `answer <...>`     | Guess the listing (alias `guess`), case-insensitively. Round 1 accepts the exact ID only (title is the clue), round 2 title/slug only (ID is the clue), rounds 3–5 any form, final round exact ID only. Right listing, wrong form: `NOTICE:`, no life lost. |
| `hint`             | Escalating hint, costing points: category (−15), title pattern (−30), exact ID (−50). Three per round, six per game; cost the score cannot cover becomes debt eaten by the next award, so hints are never free.                                             |
| `next`             | Advance after solving a round. Outside a challenge, `next` still moves the catalog cursor.                                                                                                                                                                  |
| `restart`          | Restart preserving the seed setup (default seed when never played), with the 150 pt replay debt.                                                                                                                                                            |
| `quit`             | Leave the challenge; the catalog and selection are untouched.                                                                                                                                                                                               |

Six escalating rounds: title→ID, ID→title, title pattern + category,
pattern only, category only, then category with the exact ID required.
A correct answer scores `100 × round + 25 × streak` (streak before the
answer) minus any hint/replay debt; a perfect default-seed run scores 2475
and grades **S** (grades run S/A/B/C/D on a win, D/F on a loss, from score,
wrong guesses, and hints used). A wrong answer costs one of three lives
and resets the streak, and never names what the guess matched — there is
no enumeration oracle. The challenge view always shows the `GOAL:`, score,
lives, streak, seed, hints used, wrong count and debt, plus `DANGER:`
lines at one life, with debt outstanding, and on the final round.
Clearing round 6 is **WIN**; losing the last life is **GAME OVER** and
reveals the listing.

While a challenge runs, the catalog and workspace are locked and masked:
`prev`, `launch`, `select`, presets, `undo`/`redo`, `clear` and friends
refuse with a `NOTICE:` until you `quit` (the host `add` catalog feed still
lands, unseen, so a catalog arriving mid-game is not lost). `help` shows
the challenge commands without leaving the round.

When a challenge runs without a catalog, `snapshot()` saves a short `LP1`
move history. `restore()` replays the accepted moves to recover the round,
score, hints, lives and replay penalty. Wrong guesses are recorded as misses
without their text. Transient notices such as help are discarded. A malformed
save returns to the empty launcher and cannot request a launch.

With a populated catalog, the Store still receives the bare selected ID, even
during a challenge. Restoring a bare ID starts idle and waits for the host to
supply its current authorized rows. An idle, empty catalog still saves as an
empty string.

## Verification

Run on Fleet in the ID build environment from this directory.

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/launchpad/core/main.roc
nix develop ./pkgs/id --command roc test pkgs/id/apps/launchpad/html/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/launchpad/web/build.sh
node pkgs/id/apps/launchpad/web/test.mjs
nix develop ./pkgs/id --command bash pkgs/id/apps/launchpad/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/launchpad/stdio/build.sh
printf 'add\tpersonal-1\tSketch\nadd\tgroup-7\tSketch\nnext\nlaunch\n' | pkgs/id/apps/launchpad/stdio/launchpad-stdio
```

The final line should request `group-7`. The WebAssembly test also checks
wraparound, name collisions, duplicate IDs, empty selection and restoration.

## Browse your hosted catalog in a terminal

Save the JSON response from `/try/store/api` while signed in as `catalog.json`.
Keep it private because it includes your account and group memberships.
After building stdio, feed the listings to the same Roc selector. Type
`next`, `prev` and `launch` on separate lines, then use Ctrl-D to finish.

```sh
{
  node --input-type=module <<'JS'
import { readFileSync } from "node:fs";
const { listings } = JSON.parse(readFileSync("catalog.json", "utf8"));
for (const { id, title, namespace } of listings) {
  if (!/^[!-~]+$/.test(id)) continue;
  const label = (namespace + " / " + title).replace(/[\r\n\t]/g, " ");
  console.log(["add", id, label].join("\t"));
}
JS
  cat
} | stdio/launchpad-stdio
```

## Manifest Contract (`app.toml`)

| Field                                        | Declared Value                                                                                            |
| -------------------------------------------- | --------------------------------------------------------------------------------------------------------- |
| `app.id` / `app.name` / `app.version`        | `launchpad` / `ID Launchpad` / `0.1.0`                                                                    |
| `app.primary_genre` / `app.genres`           | `productivity` / `["productivity", "dev-tool"]`                                                           |
| `program.kind` / `program.source`            | `roc-world` / `program/`                                                                                  |
| `interfaces.web.mode` / `route`              | `adapter` / `/try/store` (intentional ID Explorer catalog route, rather than `/launchpad`)                |
| `platforms.supported`                        | `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` |
| `platforms.default_surface` / `line_mode`    | `semantic` / `true`                                                                                       |
| `platforms.wasm_bundle`                      | `web/launchpad-web.wasm`                                                                                  |
| `platforms.purity` / `platforms.permissions` | `pure` / `[]`                                                                                             |

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`App.program`, `core/App.roc:9-19`) targeting the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1)
  specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`App.program`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`App.stdio_program`, `core/App.roc:21-30`) targeting the native `x64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **HTML (`html/main.roc`)**: binds
  [`../../examples/roc-html/platform.roc`](../../examples/roc-html/platform.roc)
  (`App.program`, `core/App.roc:9-19`) for the `roc-html` semantic document adapter.
- **Capabilities (`wants`)**: `core/App.roc:171-172` unconditionally returns `wants = |_m| "{}"` (zero host subscriptions or outbound requests under [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol), and [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md)), matching `purity = "pure"` and `permissions = []` in `app.toml:22-23` (39 inline `expect` checks).

## `app.toml` Manifest Drift Audit

- **Audit timestamp:** `2026-12-31T08:08:00Z` / `2026-12-31T02:08:00-06:00` (base commit `8e0c3a05e225ea5a866f67e709eb91af882052bb`; model: `Gemini` generic runtime name)
- **Manifest fields verified (`tomllib.load`):** `id = "launchpad"`, `name = "ID Launchpad"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`, `[program]` `kind = "roc-world"` (`source = "program/"`), `[interfaces.web]` `mode = "adapter"`, `route = "/try/store"`, 8 supported platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/launchpad-web.wasm"`, `purity = "pure"`, `permissions = []`.
- **Source parity (`core/App.roc`, 1,561 lines; 39 inline `expect` checks at `L1118-1538`):** `app_id = "launchpad"` and `title = "ID Launchpad"` (`L70-71`), `program` (`L9-19`), `stdio_program` (`L21-30`), `wants = |_m| "{}"` (`L171-172`), `records` (`L174-175`), and `program/main.roc`, `web/main.roc`, `stdio/main.roc`, and `html/main.roc` match declared entrypoints.
- **Discrepancies:** None (0 code-level drift).
