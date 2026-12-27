# Units and currency (`calc-units-fx`)

Unit arithmetic with dimension checking, plus currency conversion, the fourth app in the Starter Conformance Library calculator family (#21551). It is a pure (L1) Roc app that runs on `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet` and `roc-ssh`.

Every quantity is a Roc `Dec` value in SI base units with a dimension vector (length, mass, time, currency). Adding metres to seconds is refused as a dimension mismatch, and `1 ft + 3 in to cm` is exactly `38.1 cm`.

## Commands

The same line protocol works on every surface:

- `<expr>` or `<expr> to <unit>`: for example `1 mi to km`, `60 mi/h to km/h`, `3 kg * 2 m / s^2`, `100 USD to GBP` or `20 EUR + 10 USD`. Expressions use `+ - * /`, `^` with a whole exponent from -8 to 8, and parentheses; a unit written after a number multiplies it. Without `to`, the result is shown in SI base units (`m kg s`) or in EUR.
- `<n> degC|degF|K to degC|degF|K`: temperature conversion. Temperatures carry an offset, so they convert only on their own.
- `convert <expr>`: the same thing, spelled as a command
- `rates`: show where the currency rates come from
- `rate <CODE> <units per EUR>`: supply or override one rate
- `pinned`: go back to the pinned table
- `units`: list unit names
- `clear`: clear the tape

Units: `m km cm mm um in ft yd mi nmi`, `kg g mg t lb oz st`, `s ms min h hr day wk`, `L mL gal qt` (US gallon and quart), `ha acre`, `J kJ cal kcal Wh kWh`, `W kW`, `N`, `Pa kPa bar atm`, `Hz`, `degC degF K`, and currency codes.

## Currency rates

The app carries the ECB euro foreign exchange reference rates of 2026-12-09 (29 currencies plus EUR) and always shows where its rates come from: `pinned ECB 2026-12-09 (offline)`, plus any codes supplied with `rate`. Currency results are shown to two decimals.

The calculator family design marks this app L5 (optional `http.fetch`, degrading to L1 offline). No `roc-world` host delivers `http.fetch` results to Roc apps yet, so this slice ships the L1 offline mode only and declares no permissions. A host that gains fetch can feed fresh rates through the same `rate` line, and the provenance banner will name them as supplied.

## Build and test

```sh
roc test core/main.roc
bash program/build.sh   # roc-world module for id serve
bash web/build.sh       # standalone roc-web-wasm module
bash stdio/build.sh     # native roc-stdio binary
printf '1 mi to km\n100 USD to EUR\n' | ./stdio/calc-units-fx-stdio
```

Build outputs are gitignored.
