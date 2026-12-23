# Picture Frame & Mitre Cut Calculator

[Open Frame & Mitre Calculator](https://id-launchpad.developing-today.workers.dev/try/#frame-mitre-calc) to work out the rail lengths for a picture frame. Enter the artwork width and height, the frame width, and the mat border, all in centimetres.

## Commands and bounds

Single-line commands are capped at 160 UTF-8 bytes; multiline input is rejected.

- `frame <art-width> <art-height> <frame-width> <mat-border>` — compute outer rail lengths, mitre angle (`45 degrees`), and total stock length.
  - Example: `frame 30 40 3 5`. A 30×40 cm artwork with a 5 cm mat has a 40×50 cm opening; a 3 cm frame makes the outer size 46×56 cm. Output reports `Long rails: 2 x 56.00 cm`, `Short rails: 2 x 46.00 cm`, `Mitre angle: 45 degrees`, and `Total stock: 204.00 cm`.
  - Rail lengths are the long (outer) edge of each rail: `Long rails` always prints the outer height (`art_h + 2 * mat + 2 * frame_w`) and `Short rails` always prints the outer width (`art_w + 2 * mat + 2 * frame_w`), even when `art_w > art_h`.
  - Bounds: artwork width, artwork height, and frame width must be above `0` and at most `9999.99` cm; mat border must be `0` to `9999.99` cm; all four accept up to two decimal places. All arithmetic is exact hundredths — no floating point.
- `example` — run `frame 30 40 3 5`.
- `help` — show command usage.
- `reset` — clear the calculation.

Invalid commands keep the last valid inputs in `snapshot` while clearing the displayed result lines until a valid command or `help` is entered.

## Snapshots and hosts

`snapshot` saves the last valid inputs normalized to two decimals (`frame <art_w> <art_h> <frame_w> <mat>`); `restore` replays commands starting with `frame ` and falls back to a fresh session otherwise.

Declared in `app.toml`: web route `/frame-mitre-calc`, semantic default surface (`line_mode = true`), `purity = "pure"`, `permissions = []` (all calculations are local), and supported hosts `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`.
