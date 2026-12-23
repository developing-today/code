# Trip Cost

[Open Trip Cost](https://id-launchpad.developing-today.workers.dev/try/#trip-cost) to estimate fuel use, cost, and an even split among travelers. For a round trip include both legs in the distance.

On a line-based host, try `trip 300 30 3.5 2`. A 300-mile trip averaging 30 miles per gallon uses 10 gallons. At $3.50 per gallon, two people each pay $17.50.

Enter total miles from 0.01 to 99999.99 and miles per gallon from 0.01 to 9999.99, both with up to two decimal places. Choose a price from $0 to $999.999 per gallon and 1 to 100 travelers. Use the same gallon measure for efficiency and price.

The estimate covers fuel only. The app calculates cost using the exact distance and efficiency ratio, then rounds once to cents, with half cents rounded up. Each leftover cent goes to a different traveler. Displayed gallons round separately to thousandths.

Use `example` to try the sample or `reset` to clear the calculation. A saved copy stores the last valid inputs and recomputes the result on open. All calculations are local.

## Workspace Commands

- `preset save <name>` / `preset load <name>` / `preset del <name>` / `presets`
- `history` (newest first) / `history clear`
- `pin a` / `pin b` / `compare`
- `undo` / `redo`
- `export csv` / `export md` / `export json` / `export graph`

