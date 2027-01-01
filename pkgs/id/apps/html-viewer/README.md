# HTML Viewer App (`html-viewer`)

Multi-platform Lynx/w3m-style semantic TUI and sanitized HTML viewer.

## Capabilities & Invariants

- **HTML Sanitizer**: Strips `<script>...</script>`, `<style>...</style>`, and inline `on*=` event handlers; neutralizes `javascript:`, `vbscript:`, `data:text/html`, protocol-relative `//`, and backslash `/\` URLs while preserving safe text and numbered links `[1]..[9]`.
- **WASM Embed Containment**: Parses `<embed-slot kind="wasm">` (rendered via `Ui.embed_slot`) together with `<noscript>` fallback text.
- **Semantic Markup Validator**: Rejects `!important` (`CSS_IMPORTANT_FORBIDDEN`), unnamed interactive controls (`UNNAMED_INTERACTIVE_CONTROL`), banned presentation attributes `class=`/`style=` (`BANNED_PRESENTATION_ATTR`), and dangerous URL schemes (`DANGEROUS_URL_SCHEME`), and clamps contrast assertions below `4.5` to `4.5`.
- **Zero-ESC Stdio**: Escape-free plain text output via `Line.format_lines`.

## Commands

- `open <path>` — Open sample or app route (`/sample`, `/clean`, `/xss`, `/embed`, `/apps/docs-viewer`, etc.).
- `follow <1..9>` — Navigate to numbered link `[N]` (`NAVIGATED: <target>`).
- `back` — Pop navigation history.
- `links` — Display numbered link directory.
- `embed` — Load `<embed-slot kind="wasm">` page with `<noscript>` fallback.
- `sanitize <html>` — Sanitize untrusted HTML input directly.
- `validate <css_or_markup>` — Validate semantic markup/CSS and contrast assertions.
- `quit` — End session.
- `challenge` — Start Link Quest (see below); `challenge seed <n>` sets the
  question-order seed while idle, `challenge off` exits (setup preserved),
  `challenge restart` retries level 1 (seed/debt preserved).
- `answer <n>` / bare number, `hint`, `next` — Link Quest controls (below).

Every view ends with a verbatim state-aware `Buttons:` row whose labels are
exactly commands that work when typed in that state. Commands are
case/bracket-insensitive (`[Hint]` works), aliases (`play`/`quest`,
`guess`) canonicalise, and extra words or unknown commands are refused with
a `NOTICE:` and no effect.

## Link Quest (Arcade Challenge)

`challenge` starts a 6-round sanitizer quiz about the sample pages. The
seed (from `init`, or `challenge seed <n>` while idle; seed 0 is the
original order) rotates the question order, and levels above 2 rotate
further. You have 3 lives; a wrong answer costs one (`DANGER` on the last),
correct answers score 100–350 points plus a streak bonus, and `hint` costs
30 points once per round — as debt when the score cannot cover it, repaid
from the next gain and carried across `challenge off`, `challenge restart`
and `reset` so it cannot be wiped. Answer with `answer <n>`, a bare number,
or the round's four `answer <n>` buttons. While a round is live the page is
pinned to `/sample` and browsing/`sanitize`/`validate` are locked with a
`NOTICE:` (they would reveal the answers); `challenge off` unlocks them and
preserves level/seed/debt for the next run. Clearing all 6 rounds wins with
a grade (S/A/B/C); running out of lives loses (F). `next` after a win starts
a harder level, `next` after a loss retries the same level. Forged or
malformed quest saves are clamped to reachable states or discarded with a
`NOTICE:`.

## Host ABI & Platform Contracts

Declared in [`app.toml`](app.toml) and [`core/App.roc`](core/App.roc):

- **App metadata**: `id = "html-viewer"`, `name = "HTML Viewer"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`
- **Program & web interface**: `[program] kind = "roc-world"`, `source = "program/"`; `[interfaces.web] mode = "adapter"`, `route = "/html-viewer"`
- **Supported platforms (8)**: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle**: `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/html-viewer-web.wasm"`
- **Source & WANTS contract**: `app.toml:22-23` declares `purity = "impure"` and `permissions = ["http.fetch"]`, while `core/App.roc` (18 inline `expect` tests) returns `wants = |_model| "{}"` at `core/App.roc:157-158` (and asserts `wants(m1) == "{}"` at `core/App.roc:2481`), conforming to [`roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol), [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md), and [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) without yet issuing runtime `http.fetch` capability requests.
- **Host adapters**:
  - `program/main.roc` ([`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)): binds `App.program` (`core/App.roc:81-91`)
  - `web/main.roc` ([`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc), bundle `web/html-viewer-web.wasm`): binds `App.program` (`core/App.roc:81-91`)
  - `stdio/main.roc` ([`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc), host [`stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig), [`roc-stdio/README.md`](../../examples/roc-stdio/README.md)): binds `App.stdio_program` (`core/App.roc:93-102`)

## Build & Test

From the repository root inside `nix develop ./pkgs/id`:

```bash
nix develop ./pkgs/id --command roc test pkgs/id/apps/html-viewer/core/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/html-viewer/core/App.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/html-viewer/core/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/html-viewer/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/html-viewer/web/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/html-viewer/stdio/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/html-viewer/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/html-viewer/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/html-viewer/stdio/build.sh
python3 -I pkgs/id/scripts/roc_app_census.py --check --app html-viewer
```

The build scripts emit `program/html-viewer.wasm`, `web/html-viewer-web.wasm`, and `stdio/html-viewer-stdio`.

## Fleet Schedule & CI References

Automated checks and scheduled runs covering `pkgs/id` components are tracked in the repository's central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` (UTC).
- [id-check.yml](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (UTC).
- [Patch Series Exchange Contract](../../../../doc/living/patch-series-exchange.md) — flat `r3` handoff rules for producer patch series.

### Manifest (`app.toml`) Audit

Audited line-by-line against [`app.toml`](app.toml), [`core/App.roc`](core/App.roc), [`program/main.roc`](program/main.roc), [`web/main.roc`](web/main.roc), [`stdio/main.roc`](stdio/main.roc), and host ABI docs on `2026-12-31T23:00:48Z` (`origin/main` `a28d53ab675c`, producer `Gemini`, capability discrepancy noted below):

| Manifest section             | Declared value (`app.toml`)                                                                                                                                                                                             | Verified source / contract alignment                                                                                                                                                                                                                                    |
| ---------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `[app]`                      | `id = "html-viewer"`, `name = "HTML Viewer"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`                                                                            | Matches `records` `app_id = "html-viewer"` (`core/App.roc:2158`) and directory `pkgs/id/apps/html-viewer/`.                                                                                                                                                             |
| `[program]`                  | `kind = "roc-world"`, `source = "program/"`                                                                                                                                                                             | [`program/main.roc`](program/main.roc) (`L10`) binds `App.program` (`core/App.roc:91`) to [`roc-world`](../../examples/roc-world/platform.roc); standalone [`program/build.sh`](program/build.sh) builds `program/html-viewer.wasm`.                                    |
| `[interfaces.web]`           | `mode = "adapter"`, `route = "/html-viewer"`                                                                                                                                                                            | [`web/main.roc`](web/main.roc) (`L10`) binds `App.program` to [`roc-web-wasm`](../../examples/roc-web-wasm/platform.roc); standalone [`web/build.sh`](web/build.sh) builds `web/html-viewer-web.wasm`.                                                                  |
| `[platforms]` (targets)      | 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/html-viewer-web.wasm"` | [`stdio/main.roc`](stdio/main.roc) (`L10`) binds `App.stdio_program` (`core/App.roc:98`); standalone [`stdio/build.sh`](stdio/build.sh) builds `stdio/html-viewer-stdio`. `core/App.roc` has 18 inline `expect` checks (`L2466-2796`).                                  |
| `[platforms]` (capabilities) | `purity = "impure"`, `permissions = ["http.fetch"]`                                                                                                                                                                     | **Discrepancy:** `wants = \|_model\| "{}"` (`core/App.roc:157-158`, asserted at `L2481`) never requests `http.fetch` at runtime; reconcile `app.toml:22-23` or wire `http.fetch` requests in `wants` per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md). |
