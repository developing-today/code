# Picture Frame & Mitre Cut Calculator

[Open Frame & Mitre Calculator](https://id-launchpad.developing-today.workers.dev/try/#frame-mitre-calc) to work out the rail lengths for a picture frame. Enter the artwork width and height, the frame width, and the mat border, all in centimetres.

On a line-based host, try `frame 30 40 3 5`. A 30×40 cm artwork with a 5 cm mat has a 40×50 cm opening; a 3 cm frame makes the outer size 46×56 cm. Cut two long rails at 56.00 cm and two short rails at 46.00 cm, each end mitred at 45 degrees, for 204.00 cm of stock in total. Rail lengths are the long (outer) edge of each rail.

Use an artwork size and frame width above 0 and a mat border of 0 or more, each at most 9999.99 cm with up to two decimal places. All arithmetic is exact hundredths — no floating point.

Use `example` to try the sample or `reset` to clear the calculation and any campaign (saved presets, history and pins are kept). Command verbs are case-insensitive (`Play`, `FRAME 30 40 3 5`); preset names keep their case. A saved copy stores the canonical last valid inputs and falls back to the initial state on malformed input. All calculations are local.

## Workspace & ASCII Diagram

This `featured` utility includes `id-utility-kit` workspace support:

- Built-in frame presets: `templates`, `template <name>` (`photo`, `poster`, `gallery`, `square`, `canvas`, `pano`)
- Saved presets: `preset save <name>`, `preset load <name>`, `preset del <name>`, `presets`
- History & undo/redo: `history`, `history clear`, `undo`, `redo`
- Pin & side-by-side compare: `pin a`, `pin b`, `pin a <seq>`, `pin b <seq>`, `pin clear`, `compare`
- Escape-free ASCII mitred frame diagram (`<= 78` cols): `diagram` (alias `ascii`)
- Exports: `export csv`, `export md`, `export json`, `export graph`

## Manifest, Build, and Test

- **App ID & Route:** `frame-mitre-calc` (`version = "0.1.0"`, `[program] kind = "roc-world"`, `source = "program/"`, web adapter route `/frame-mitre-calc`, `wasm_bundle = "web/frame-mitre-calc-web.wasm"`).
- **Supported Platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`).
- **Purity & Wants:** `purity = "pure"`, `permissions = []` (`core/App.roc` returns `wants = |_model| "{}"`).
- **Tests & Build:** `roc test core/main.roc` (33 inline `expect` tests in `core/App.roc`), `bash program/build.sh`, `bash web/build.sh`, `bash stdio/build.sh`, and `node test-web.mjs` (from `pkgs/id/apps/frame-mitre-calc/`).

## Challenge campaign

Type `play` for an 8-frame arcade campaign: exact total stock in centimetres for each artwork, mat and frame, with awards growing each job and a letter grade (S/A/B/C/D) on a win. Three tries per job, three lives, staged `hint`s that shave the award, `skip` to forfeit a job for a life without revealing the answer, `restart` to start over, `next` after a win or loss, `quit` to leave. `pick <n>` or `+`/`-` (optionally `+ <step>`) sets your pick and `answer` commits it (or `answer <n>`, or a bare number); `undo` takes back a pick change only — answers, hints and skips are final, so tries, lives and points cannot be refunded. The declared `Buttons: [Play] [Answer] [+] [-] [Hint] [Undo] [Skip] [Next] [Quit] [Reset]` row labels, the Panel actions and lowercase text all drive the same commands. The calculator, `example` and the workspace are locked mid-job so a stale result, diagram or preset cannot answer or rewind it; using the calculator after a campaign clears it, and `next`/`restart`/`quit` keep your calculation and workspace. Campaign state rides in the snapshot after the calculator command; legacy snapshots restore (a legacy pre-answer undo slot is dropped rather than refundable), and impossible campaign states fall back to the initial state.
