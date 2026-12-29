# PWM Calculator

Work out pulse-width modulation numbers without a spreadsheet. Three commands share one panel:

- `pwm 2kHz 25 4` turns a frequency and a duty cycle into the period and the high and low times, and, when a supply voltage is given, the average output: 2 kHz is a 500 us period, 25% of it is 125 us high and 375 us low, and a quarter of 4 V averages 1 V.
- `period 10ms 2ms` goes the other way: a 10 ms period with a 2 ms pulse is 100 Hz at 20% duty.
- `timer 16MHz 6kHz 8` picks the prescaler (1, 8, 64, 256 or 1024, as on a typical 8-bit microcontroller timer) and the count that come closest to a target frequency for a counter of the given width, then gives the TOP value, the actual frequency and its error, and the compare value for the duty asked (50% unless given): /64 and 42 counts make 16 MHz / 2688 = 5952.381 Hz, 0.794% (7937 ppm) low, and compare 21 gives 50%. The counter width defaults to 16 bits; on a tie the smaller prescaler wins, for finer duty steps.

Frequencies take a plain number in hertz or `k`, `kHz`, `M` or `MHz`, up to 1 GHz. Times need a unit, `s`, `ms`, `us` or `ns`, from 1 ns to 1000 s. Duty is a percentage above 0 and up to 100 with up to two decimals, and the supply up to 1000 V. Numbers take up to nine digits, six of them after the point. The `example`, `help` and `reset` commands work across hosts.

All arithmetic is in integers: frequencies in millihertz, times in picoseconds, duty in hundredths of a percent and voltages in millivolts, each division rounded half up. The average voltage assumes an ideal switch into a resistive load. The timer figures assume fast PWM, where the counter runs from 0 to TOP and the output is high while it is below the compare value. It makes no network requests.

## Platforms and Build

Declared in `app.toml`:

- **App ID / Metadata:** `id = "pwm-frequency"`, `name = "PWM Calculator"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`
- **Program:** `[program] kind = "roc-world"`, `source = "program/"`
- **Platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & Input:** `default_surface = "semantic"`, `line_mode = true`
- **Web Interface:** `[interfaces.web] mode = "adapter"`, `route = "/pwm-frequency"`, `wasm_bundle = "web/pwm-frequency-web.wasm"`
- **Purity & Permissions:** `purity = "pure"`, `permissions = []` (`app.toml:22-23`, matching `wants = |_model| "{}"` at `core/App.roc:66-67`)

From the repository root (remote CI is the supported verification path; `core/App.roc` contains 52 inline `expect` tests):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/pwm-frequency/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/pwm-frequency/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/pwm-frequency/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/pwm-frequency/stdio/build.sh
node pkgs/id/apps/pwm-frequency/test-web.mjs
```

## Challenge mode

Type `play` for an 8-job arcade campaign over this calculator's own maths:
high times, duty, period, average voltage, and timer TOP values, each with
an exact whole-number answer. The campaign seed picks one of four number
sets per job and advances after every win, loss or quit, so a replay is
not the memorised answers. Answer with `answer <n>`, a bare number, or
move the pick with `+`/`-` (or `up`/`down` for ten) and commit with
`answer`. Each job awards 50 + 25 per job number + 25 per unused try + 10
per streak, minus 15 per hint; a miss costs 10 points. The final score
(perfect 1980) earns a grade from S to F. Three tries a job, three lives
a campaign, three staged hints a job (`hint`, never refunded), `undo`
takes back a pick move only, `score` checks standing, `next` starts a new
campaign after a win or loss, `quit` leaves. DANGER warnings flag the
last try and last life. The calculator, `example` and `reset` pause while
a job is live (a notice, nothing changed); using the calculator after a
win or loss clears the campaign, and `reset` then keeps the calculator
setup. Junk input (extra words, non-numbers) is refused with no state
change and no try used. The state-aware `Buttons:` row in the view lists
only commands that work right now, each label the exact typed command
(`[play] [example] [help] [reset]` while idle; `[answer] [+] [-] [up]
[down] [hint] [score] [quit] [help]` mid-job, with `[undo]` once a pick
move can be taken back; `[next] [quit] [example] [help] [reset]` after a
win or loss), so the button deck, text box and terminal all drive the
same commands. Campaign state rides in a `game ...` snapshot suffix (seed
last), bounded to reachable states, so older calculator and game
snapshots restore unchanged.

## Host ABI & Platform Contracts

- **Core entrypoint & purity:** [`core/App.roc`](core/App.roc) exports `App.program` (`core/App.roc:15-25`) and `App.stdio_program` (`core/App.roc:27-36`) with `wants = |_model| "{}"` (`core/App.roc:66-67`), matching [`app.toml`](app.toml) lines 22–23 (`purity = "pure"`, `permissions = []`) under [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol), and [`../../examples/roc-web-wasm/ABI.md#capability-protocol`](../../examples/roc-web-wasm/ABI.md#capability-protocol).
- **Host adapters:** [`program/main.roc`](program/main.roc) binds `App.program` to [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc) ([`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md), `plaza_*` v1); [`web/main.roc`](web/main.roc) binds `App.program` to [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) ([`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md), `web_*` v1, bundle `web/pwm-frequency-web.wasm`); [`stdio/main.roc`](stdio/main.roc) binds `App.stdio_program` to [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) ([`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md), driven by [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig), `roc_init`/`roc_update`/`roc_view`).
- **Web & text-protocol routing:** `[interfaces.web]` declares `mode = "adapter"` at `route = "/pwm-frequency"`, and the remaining declared adapters (`roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) share the same deterministic `semantic` surface (`line_mode = true`).
