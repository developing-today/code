# Wire Gauge Ampacity and Voltage Drop (awg-wire-drop)

A wire gauge and voltage-drop calculator for `roc-world`, `roc-web-wasm` and `roc-stdio` (#26015).

The app is pure and exact. Every figure is a Roc `Dec`. Resistance comes from the conductor's cross-section and the metal's resistivity at 20 C, 0.017241 ohm mm2/m for copper and 0.028264 for aluminium. Results are rounded half up to three decimals.

## Commands

| Command                                 | Effect                                                                    |
| --------------------------------------- | ------------------------------------------------------------------------- |
| `wire awg=\|mm2= [metal=]`              | The size, resistance per km and, for AWG 14 to 4/0, the NEC 310.16 rating |
| `drop awg=\|mm2= i= len= [v=] [metal=]` | The drop along one conductor and around the round trip                    |
| `pick i= len= v= [max=] [metal=]`       | The thinnest AWG whose round-trip drop stays within `max` percent         |
| `save`                                  | Keep the current result in the saved list (50 at most)                    |
| `clear`                                 | Forget the current result                                                 |
| `help`, `quit`                          | Show the commands, or end the session                                     |

A gauge runs from 30 to 4/0, and `0`, `00`, `000` and `0000` stand for 1/0 to 4/0. A current takes `A` or `mA` and a bare number is amps. A length is one way, in `m` or `ft`, and a bare number is metres. `v=` is the supply in volts and adds each drop as a percentage of it. `max=` defaults to 3 percent. `metal=` is `cu` (the default) or `al`.

`pick` also keeps the current within the 75 C rating of the gauge it picks, or of the nearest thicker gauge with a rating. The ampacity is the NEC 310.16 table for up to three current-carrying conductors at 30 C ambient. `ocpd<=` is the 240.4(D) breaker limit for small conductors. The figures are a guide, not a substitute for the local electrical code.

## Examples

```text
wire awg=12                      -> area=3.309 mm2 dia=2.053 mm R=5.211 ohm/km ampacity=20/25/30 A at 60/75/90C ocpd<=20 A
drop awg=12 i=10 len=15m v=12    -> one-way=0.782 V (6.513%) round-trip=1.563 V (13.027%)
pick i=10 len=15m v=12           -> awg=5 round-trip=0.308 V (2.57%) ampacity=not tabled for awg=5
pick i=100 len=1 v=12            -> awg=3 round-trip=0.129 V (1.077%) ampacity=85/100/115 A at 60/75/90C
```

A refused command changes nothing and says why, for example `ERROR: metal=gold must be cu or al`.

## Records and saves

Records carry the current input and result, the saved list, the journal and the step count.

A snapshot holds the current input, the saved inputs and the journal, never a result. A restore works every result out again from its input. It refuses a snapshot whose input no longer computes or that holds more than 50 saved entries, and starts empty instead.

## Build and test

From `pkgs/id`, inside `nix develop`:

```sh
roc test apps/awg-wire-drop/core/main.roc
bash apps/awg-wire-drop/program/build.sh
bash apps/awg-wire-drop/web/build.sh
bash apps/awg-wire-drop/stdio/build.sh
```

The `program/`, `web/` and `stdio/` adapters each wrap `core/App.roc`.
