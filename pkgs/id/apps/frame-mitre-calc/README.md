# Picture Frame & Mitre Cut Calculator

[Open Frame & Mitre Calculator](https://id-launchpad.developing-today.workers.dev/try/#frame-mitre-calc) to work out the rail lengths for a picture frame. Enter the artwork width and height, the frame width, and the mat border, all in centimetres.

On a line-based host, try `frame 30 40 3 5`. A 30×40 cm artwork with a 5 cm mat has a 40×50 cm opening; a 3 cm frame makes the outer size 46×56 cm. Cut two long rails at 56.00 cm and two short rails at 46.00 cm, each end mitred at 45 degrees, for 204.00 cm of stock in total. Rail lengths are the long (outer) edge of each rail.

Use an artwork size and frame width above 0 and a mat border of 0 or more, each at most 9999.99 cm with up to two decimal places. All arithmetic is exact hundredths — no floating point.

Use `example` to try the sample or `reset` to clear the calculation. A saved copy stores the canonical last valid inputs and falls back to the initial state on malformed input. All calculations are local.

## Workspace & ASCII Diagram

This `featured` utility includes `id-utility-kit` workspace support:

- Built-in frame presets: `templates`, `template <name>` (`photo`, `poster`, `gallery`, `square`, `canvas`, `pano`)
- Saved presets: `preset save <name>`, `preset load <name>`, `preset del <name>`, `presets`
- History & undo/redo: `history`, `history clear`, `undo`, `redo`
- Pin & side-by-side compare: `pin a`, `pin b`, `pin a <seq>`, `pin b <seq>`, `pin clear`, `compare`
- Escape-free ASCII mitred frame diagram (`<= 78` cols): `diagram` (alias `ascii`)
- Exports: `export csv`, `export md`, `export json`, `export graph`
