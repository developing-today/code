# Ohm, LED and Divider (ohms-led-divider)

An Ohm's law, LED resistor and voltage-divider calculator targeting `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet` and `roc-ssh` (#26013).

The app is pure and exact. Every quantity is a Roc `Dec`, so 5 V across 150 ohm is 33.333333333333333333 mA, not a float near it. Results are shown with a metric prefix and rounded half up to three decimals.

## Manifest and protocol contract

From `app.toml` and `core/App.roc`:

- **App ID / Name / Route**: `ohms-led-divider` / `Ohm, LED and Divider` / `/ohms-led-divider`
- **Mode & Surface**: `mode = "adapter"`, `default_surface = "semantic"`, `line_mode = true`
- **Supported platforms**: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Web bundle**: `web/ohms-led-divider-web.wasm`
- **Purity & Permissions**: `purity = "pure"`, `permissions = []`
- **Wants**: `wants = |_model| "{}"` (no host capabilities requested)
- **Limits**: `max_saved = 50`, `max_journal = 200`, `max_value = 1000000000.0` (`10^9`)

## Commands

| Command                                   | Effect                                                                       |
| ----------------------------------------- | ---------------------------------------------------------------------------- |
| `ohm` with any two of `v=` `i=` `r=` `p=` | Work out the other two of voltage, current, resistance and power             |
| `led supply= vf= i= [count=]`             | Size the series resistor for one or more LEDs in series                      |
| `divider vin= r1= r2= [load=]`            | A divider's output, with an optional load across `r2`; `div` is short for it |
| `save`                                    | Keep the current result in the saved list (50 at most)                       |
| `clear`                                   | Forget the current result (`last_msg = "CLEARED"`, keeping saved entries)    |
| `help`, `quit`                            | Show the commands, or end the session (`last_msg = "BYE ohms-led-divider"`)  |

Values take an optional metric prefix (`u`, `m`, `k` or `K`, `M`) and unit (`V`, `A`, `W`, `ohm`, `ohms`, in either case): `20mA`, `10k`, `2.2kohm` and `5V` all read.

The LED result names the smallest common resistor rating (1/8 W to 10 W) that is at least twice the power the resistor burns.

## Examples

```text
led supply=5 vf=2 i=20mA      -> R=150 ohm P=60 mW rating=0.125 W
divider vin=9 r1=10k r2=10k   -> Vout=4.5 V I=450 uA
ohm v=5 i=0.02                -> V=5 V I=20 mA R=250 ohm P=100 mW
```

A refused command changes nothing and says why, for example `ERROR: ohm needs exactly two of v= i= r= p=, got 1`, `ERROR: the LEDs drop 4 V, which leaves nothing for a resistor on 3 V`, `ERROR: nothing_to_save` (when saving with no current result) or `ERROR: saved_list_full 50` (when the saved list already has 50 entries).

## Records and saves

`records` emits JSON with keys `app_id` (`"ohms-led-divider"`), `input`, `result`, `saved` (array of `{ input, result }` objects), `journal` (string array capped at `200`), `steps`, and `last_msg`.

`snapshot` emits JSON with keys `v` (`"OHMS1"`), `input`, `saved` (array of input strings only, never results), `journal`, `steps`, and `last_msg`.

`restore` requires valid JSON with `v == "OHMS1"`, `saved` length `<= 50`, and every `input` and `saved` entry recomputing cleanly via `compute(Line.parse_line(...))`. It trims `journal` to the last `200` entries and falls back to `init(0)` on any failure.

## Manifest & Platforms

Declared in `app.toml` (`id = "ohms-led-divider"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, web adapter route `/ohms-led-divider`):

- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/ohms-led-divider-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`core/App.roc` returns `wants = |_model| "{}"` and defines 44 `expect` checks)

## Build and test

From `pkgs/id`, inside `nix develop` (`core/App.roc` contains 44 `expect` tests):

```sh
roc test apps/ohms-led-divider/core/main.roc
bash apps/ohms-led-divider/program/build.sh
bash apps/ohms-led-divider/web/build.sh
bash apps/ohms-led-divider/stdio/build.sh
```

The `program/`, `web/` and `stdio/` adapters each wrap `core/App.roc` and produce `program/ohms-led-divider.wasm`, `web/ohms-led-divider-web.wasm` and `stdio/ohms-led-divider-stdio`.
