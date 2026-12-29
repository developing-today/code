# Picture Frame & Mitre Cut Calculator

[Open Frame & Mitre Calculator](https://id-launchpad.developing-today.workers.dev/try/#frame-mitre-calc) to work out the rail lengths for a picture frame. Enter the artwork width and height, the frame width, and the mat border, all in centimetres.

On a line-based host, try `frame 28 38 3 4` (the `example` sample, which is never a campaign job). A 28×38 cm artwork with a 4 cm mat has a 36×46 cm opening; a 3 cm frame makes the outer size 42×52 cm. Cut two long rails at 52.00 cm and two short rails at 42.00 cm, each end mitred at 45 degrees, for 188.00 cm of stock in total. Rail lengths are the long (outer) edge of each rail.

Use an artwork size and frame width above 0 and a mat border of 0 or more, each at most 9999.99 cm with up to two decimal places. All arithmetic is exact hundredths — no floating point.

Use `example` to try the sample or `reset` to clear the calculation and any campaign (saved presets, history and pins are kept). Command verbs are case-insensitive (`Play`, `FRAME 28 38 3 4`); preset names keep their case. A saved copy stores the canonical last valid inputs and falls back to the initial state on malformed input. All calculations are local.

## Workspace & ASCII Diagram

This `featured` utility includes `id-utility-kit` workspace support:

- Built-in frame presets: `templates`, `template <name>` (`photo`, `poster`, `gallery`, `square`, `canvas`, `pano`)
- Saved presets: `preset save <name>`, `preset load <name>`, `preset del <name>`, `presets`
- History & undo/redo: `history`, `history clear`, `undo`, `redo`
- Pin & side-by-side compare: `pin a`, `pin b`, `pin a <seq>`, `pin b <seq>`, `pin clear`, `compare`
- Escape-free ASCII mitred frame diagram (`<= 78` cols): `diagram` (alias `ascii`)
- Exports: `export csv`, `export md`, `export json`, `export graph`

## Manifest, Build, and Test

- **App ID, Genres & Route (`app.toml`):** `frame-mitre-calc` (`name = "Picture Frame & Mitre Cut Calculator"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, route `/frame-mitre-calc`, `wasm_bundle = "web/frame-mitre-calc-web.wasm"`).
- **Supported Platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`).
- **Purity & Wants:** `purity = "pure"`, `permissions = []` (`core/App.roc:80` returns `wants = |_model| "{}"`).
- **Tests & Build:** From the repository root (remote CI is the supported verification path; 38 inline `expect` tests in `core/App.roc`):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/frame-mitre-calc/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/frame-mitre-calc/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/frame-mitre-calc/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/frame-mitre-calc/stdio/build.sh
nix develop ./pkgs/id --command node pkgs/id/apps/frame-mitre-calc/test-web.mjs
```

## Challenge campaign

Type `play` for an 8-frame arcade campaign: exact total stock in centimetres for each artwork, mat and frame, with awards growing each job and a letter grade (S/A/B/C/D/F; a loss grades F, or D if most jobs were cleared). The seed deals one of three job layouts (seed 0 is the original set), and no job matches the `example` sample or a built-in template, so those cannot answer a job. Three tries per job and three lives at tier 1; staged `hint`s shave the award and stay bought through retries and skips, `skip` forfeits a life without revealing the answer, and running out of tries retries the job without revealing it either. Winning escalates: `next` deals a new layout at a harder tier (2 tries per job, pricier hints). Losing eases: `next` deals a new layout at the same tier with 4 lives. `restart`, `quit` and `reset` mid-campaign also advance the layout, so bought hints and probed answers cannot be replayed for a fresh score. `pick <n>` or `+`/`-` (optionally `+ <step>`) sets your pick and `answer` commits it (or `answer <n>`, or a bare number); `undo` takes back a pick change only — answers, hints and skips are final, so tries, lives and points cannot be refunded. Junk and extra-argument input is a loud `ERROR:`/`NOTICE:` and changes nothing. The `Buttons:` row is state-aware — idle offers `[Play] [Example] [Reset] [Help]`, mid-job `[Answer] [+] [-] [Hint] [Skip] [Quit] [Reset] [Help]` (with `[Undo]` only when a pick change can be taken back), and after a win or loss `[Next] [Quit] [Reset] [Help]` — and every label, the Panel actions, the text box and the terminal all drive the same verbatim commands. The calculator, `example` and the workspace are locked mid-job so a stale result, diagram or preset cannot answer or rewind it; using the calculator after a campaign clears it and banks the pending escalation/ease, and `next`/`restart`/`quit` keep your calculation and workspace. Campaign state rides in the snapshot after the calculator command, with `variant1`/`variant2`, `tier2`/`tier3` and `ease1` suffix words when non-default; legacy snapshots restore on the original layout (a legacy pre-answer undo slot is dropped rather than refundable), and impossible campaign states (unreachable score, streak, lives or tries) fall back to the initial state.

## Host ABI & Platform Contracts

- **Canonical specs:** [`roc-world/ABI.md`](../../examples/roc-world/ABI.md), [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md), [`roc-stdio/README.md`](../../examples/roc-stdio/README.md), and [`id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md).
- **Platform bindings:**
  - `program/main.roc` binds `App.program` (`core/App.roc:21`, wrapped via `Panel.keep_status`) to `../../../examples/roc-world/platform.roc`.
  - `web/main.roc` binds `App.program` (`core/App.roc:21`) to `../../../examples/roc-web-wasm/platform.roc` (`wasm_bundle = "web/frame-mitre-calc-web.wasm"`).
  - `stdio/main.roc` binds `App.stdio_program` (`core/App.roc:28`) directly to `../../../examples/roc-stdio/platform.roc`.
- **Manifest & capability parity (`app.toml` vs `core/App.roc`):**
  - `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`.
  - `purity = "pure"` and `permissions = []` match `wants` (`core/App.roc:79-80`, `wants = |_model| "{}"`), with zero runtime capability requests and 38 inline `expect` checks in `core/App.roc`.
