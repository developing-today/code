# Ohm, LED and Divider (ohms-led-divider)

An Ohm's law, LED resistor and voltage-divider calculator declaring all eight platforms in `app.toml` (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) with `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, and `permissions = []` (#26013).

The app is pure and exact. Every quantity is a Roc `Dec`, so 5 V across 150 ohm is 33.333333333333333333 mA, not a float near it. Results are shown with a metric prefix and rounded half up to three decimals.

## Commands

| Command                                   | Effect                                                                       |
| ----------------------------------------- | ---------------------------------------------------------------------------- |
| `ohm` with any two of `v=` `i=` `r=` `p=` | Work out the other two of voltage, current, resistance and power             |
| `led supply= vf= i= [count=]`             | Size the series resistor for one or more LEDs in series                      |
| `divider vin= r1= r2= [load=]`            | A divider's output, with an optional load across `r2`; `div` is short for it |
| `save`                                    | Keep the current result in the saved list (50 at most)                       |
| `clear`                                   | Forget the current result                                                    |
| `help`, `quit`                            | Show the commands, or end the session                                        |

Values take an optional metric prefix (`u`, `m`, `k` or `K`, `M`) and unit (`V`, `A`, `W`, `ohm`, `ohms`, in either case): `20mA`, `10k`, `2.2kohm` and `5V` all read.

The LED result names the smallest common resistor rating (1/8 W to 10 W) that is at least twice the power the resistor burns.

## Examples

```text
led supply=5 vf=2 i=20mA      -> R=150 ohm P=60 mW rating=0.125 W
divider vin=9 r1=10k r2=10k   -> Vout=4.5 V I=450 uA
ohm v=5 i=0.02                -> V=5 V I=20 mA R=250 ohm P=100 mW
```

A refused command changes nothing and says why, for example `ERROR: ohm needs exactly two of v= i= r= p=, got 1` or `ERROR: the LEDs drop 4 V, which leaves nothing for a resistor on 3 V`.

## Records and saves

Records carry the current input and result, the saved list, the journal and the step count.

A snapshot holds the current input, the saved inputs and the journal, never a result. A restore works every result out again from its input. It refuses a snapshot whose input no longer computes or that holds more than 50 saved entries, and starts empty instead.

## Build and test

From `pkgs/id`, inside `nix develop`:

```sh
roc test apps/ohms-led-divider/core/main.roc
bash apps/ohms-led-divider/program/build.sh
bash apps/ohms-led-divider/web/build.sh
bash apps/ohms-led-divider/stdio/build.sh
```

The `program/`, `web/` and `stdio/` adapters each wrap `core/App.roc`.
