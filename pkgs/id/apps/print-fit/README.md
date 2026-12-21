# Print Fit

Open [Print Fit](https://id-launchpad.developing-today.workers.dev/try/#print-fit) or use a line-based host.

Enter `print 3600 2400 10 8` for a 3600 by 2400 pixel picture on a printable area 10 inches wide and 8 inches tall. The whole photo fits at 10 by 6.67 inches. Filling the paper trims 16.67% of the width and leaves 300 pixels per inch.

Use the image width and height in whole pixels from 1 to 999999, then the printable width and height in inches from 0.01 to 9999.99. Enter dimensions after margins with the page already oriented for printing. Swap the final two numbers to compare a rotated page. This planner reads dimensions only. It never opens or uploads your image.

Both layouts preserve the original aspect ratio. Crop percentages express the total removed from the named dimension across both edges. Size and loss estimates round to hundredths. Density rounds down to whole pixels per inch. All comparisons use exact input ratios before rounding.

The web, world and line hosts share the same pure Roc logic. Use `example` to load the sample or `reset` to clear it. A snapshot stores the last valid command in normalized form. Rejected inputs retain that save.

## Workspace commands

- `preset save <name>`, `preset load <name>`, `preset del <name>`, `presets` — manage named presets.
- `history`, `history clear` — list recent calculations (newest first) or clear history.
- `pin a`, `pin b`, `compare` — pin calculations to A/B slots and compare them side by side.
- `undo`, `redo` — step backward and forward through committed calculations.
- `export csv`, `export md`, `export json`, `export graph` — export workspace state.

