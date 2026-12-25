# PWM Calculator

Work out pulse-width modulation numbers without a spreadsheet. Three commands share one panel:

- `pwm 1kHz 25 5` turns a frequency and a duty cycle into the period and the high and low times, and, when a supply voltage is given, the average output: 1 kHz is a 1 ms period, 25% of it is 250 us high and 750 us low, and a quarter of 5 V averages 1.25 V.
- `period 20ms 1.5ms` goes the other way: a 20 ms period with a 1.5 ms pulse is 50 Hz at 7.5% duty, the classic hobby servo signal.
- `timer 16MHz 3kHz 8` picks the prescaler (1, 8, 64, 256 or 1024, as on a typical 8-bit microcontroller timer) and the count that come closest to a target frequency for a counter of the given width, then gives the TOP value, the actual frequency and its error, and the compare value for the duty asked (50% unless given): /64 and 83 counts make 16 MHz / 5312 = 3012.048 Hz, 0.402% (4016 ppm) high, and compare 42 gives 50.6%. The counter width defaults to 16 bits; on a tie the smaller prescaler wins, for finer duty steps.

Frequencies take a plain number in hertz or `k`, `kHz`, `M` or `MHz`, up to 1 GHz. Times need a unit, `s`, `ms`, `us` or `ns`, from 1 ns to 1000 s. Duty is a percentage above 0 and up to 100 with up to two decimals, and the supply up to 1000 V. Numbers take up to nine digits, six of them after the point. The `example`, `help` and `reset` commands work across hosts.

All arithmetic is in integers: frequencies in millihertz, times in picoseconds, duty in hundredths of a percent and voltages in millivolts, each division rounded half up. The average voltage assumes an ideal switch into a resistive load. The timer figures assume fast PWM, where the counter runs from 0 to TOP and the output is high while it is below the compare value. It makes no network requests.

## Platforms and Build

Declared in `app.toml`:

- **Platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & Input:** `default_surface = "semantic"`, `line_mode = true`
- **Web Interface:** `route = "/pwm-frequency"`, `wasm_bundle = "web/pwm-frequency-web.wasm"`
- **Purity & Permissions:** `purity = "pure"`, `permissions = []` (matches `wants = |_model| "{}"` in `core/App.roc`)

Build and check from `pkgs/id/apps/pwm-frequency/`:

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
node test-web.mjs
```

## Challenge mode

Type `play` for an 8-round challenge over this calculator's own maths:
guess the exact whole-number answer (`guess <n>` or a bare number, or move
the pick with `+`/`-` and commit with `guess`). Three tries a round, three
lives a campaign; `hint` shaves the award, streaks raise it, `next`
restarts after a win or loss, `quit` leaves. The calculator pauses while a
round is live. Buttons for Play/Guess/Hint/Next are declared for the
default-controls deck; text input and the Quake terminal drive the same
commands.
