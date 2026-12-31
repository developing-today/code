# Lending Desk

Lending Desk is a local demonstration of checking synthetic workshop tools
in and out. The sample equipment is `DRILL-01`, `LADDER-02` and `SAW-03`;
the sample borrower codes are `BORROWER-ALICE` and `BORROWER-BOB`.

On the terminal, try:

```text
list
checkout DRILL-01 BORROWER-ALICE
checkout DRILL-01 BORROWER-ALICE
return DRILL-01 BORROWER-ALICE
```

The first checkout makes the drill unavailable, the repeated checkout is
rejected without making a second loan, and the return makes the drill
available again. The web surface has typed equipment and borrower fields
with Check out and Return buttons; it calls the same operations as the
terminal surface.

## Share availability without borrower codes

The full desk shows the borrower code for a checked-out item. In the web
app, select **Preview availability** for an equipment-only view and **Back
to Lending Desk** to return. In the terminal, type `glance` for the same view or
`csv` for CSV with the columns `equipment_code,name,available`.
Type `desk` to return to editing. Neither preview changes active loans.
Use a preview or the CSV to share availability, not the full desk or a saved
snapshot.

## Challenge: clear the lending desk

Type `challenge` (or `play`/`start`) on the terminal, or `help` for the
full command list, to start a 6-round challenge over this desk's own
rules: double checkout, wrong-borrower return, unknown-code check order,
borrower-free sharing, duplicate-loan snapshot rejection, and a combined
checkout/return sequence as the finale. The app seed picks one of four
question orders for the first five rounds, and `restart`, `next` and
`quit` advance the order, so a memorised run cannot be farmed verbatim.
The prompts are hypotheticals about the sample catalog and never read
live loans. While a run is live the desk tool is locked and masked:
checkout, return, list, example, glance, csv and reset answer `NOTICE`
and change nothing, and borrower codes disappear from the rows, form
and records, so the live desk cannot be used as an oracle. Existing
loans are preserved untouched across start, restart, win, lose and quit.

Answer with `answer <n>` or a bare `1`-`4`. A correct answer banks
`75 + 25 * round`, plus 10 per current streak, minus the hint cost
(`hint`, at most 3 staged hints per round, costing `20 + 10*(round-1)`
award each; repeats past the cap add nothing). A wrong answer costs
`10 + 5*(round-1)` points, resets the streak, and costs one of 3 lives;
the round is retried, `GOAL` states the target every round, and
`DANGER` warns what a mistake costs (loudest on the last life). Clear
all 6 rounds to win, or lose all 3 lives for game over; either ending
shows the final score and a grade (S/A/B/C/D) and unlocks the desk.
`next` starts again after an ending, `restart` resets score and lives
mid-run while preserving loans, and `quit` leaves the challenge. Every
surface declares a state-aware `Buttons:` row — idle
`Buttons: [Challenge] [Help] [List] [Example] [Glance] [Reset]`,
playing `Buttons: [Answer 1] [Answer 2] [Answer 3] [Answer 4] [Hint]
[Restart] [Quit] [Help]`, finished `Buttons: [Next] [Challenge] [Quit]
[Help] [List] [Glance] [Reset]`, preview `Buttons: [Desk]` — and each
label works typed verbatim, brackets and any case, so the
default-controls deck, text box and terminal all drive the same
commands; aliases (`play`, `retry`, `leave`, `preview`, `back`, …) and
equipment/borrower codes are case-insensitive too. Idle snapshots keep
their legacy bytes, records only gain an additive `buttons` field, and
the `csv` output stays pure equipment-only CSV with no button row.

## Continue from a saved desk

A host can save the guest's v1 loan snapshot and hand it to a compatible
guest. This private snapshot includes borrower codes, and it also carries
the challenge state (including the question-order variant) while a run
is active or finished; snapshots saved before the challenge existed
restore with the challenge off, and a malformed or unreachable
challenge block (for example a perfect score claimed in round 1) is
dropped to idle without blocking loan restore. The tested handoff
opens a fresh browser Wasm guest from a Plaza snapshot, and a fresh Plaza
guest from a browser snapshot. A repeat checkout or return does not
create a second change. This verifies guest portability, not automatic
host backups or synchronization between concurrently edited desks.

A typed code identifies a sample record. It does not authenticate a
borrower or grant access. Offline conflict resolution, QR/NFC readers
and physical-hardware checks remain separate work under
[issue #22588](https://github.com/developing-today/code/issues/22588).

## Hosts and checks

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/lending/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/lending/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/lending/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/lending/stdio/build.sh
```

The shared Roc core is used by all three entry points. The web and terminal
builds are the required surfaces for this slice; `program/` is the packaged
Plaza world entry point.

## Manifest metadata

Declared in `app.toml`:

- **App metadata:** `id = "lending"`, `name = "Lending Desk"`, `version = "0.1.0"`, `primary_genre = "utility"`, `genres = ["utility", "everyday-tool"]`
- **Program & web interface:** `[program] kind = "roc-world"`, `source = "program/"`; `[interfaces.web] mode = "adapter"`, `route = "/lending"`
- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/lending-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`core/App.roc:816-817` returns `wants = |_model| "{}"` and `core/App.roc` includes 13 inline `expect` tests)

## Host ABI & Platform Contracts

- **Core entrypoint & purity:** [`core/App.roc`](core/App.roc) exports `App.program` and `App.stdio_program` with `wants = |_model| "{}"` (`core/App.roc:816-817`, per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)), matching [`app.toml`](app.toml) (`purity = "pure"`, `permissions = []`).
- **Host adapters:** `program/main.roc` ([`roc-world`](../../examples/roc-world/ABI.md)) and `web/main.roc` ([`roc-web-wasm`](../../examples/roc-web-wasm/ABI.md), bundle `web/lending-web.wasm`) bind `App.program`; `stdio/main.roc` ([`roc-stdio`](../../examples/roc-stdio/README.md)) binds `App.stdio_program`.
- **Web & text-protocol routing:** `[interfaces.web]` declares `mode = "adapter"` at `route = "/lending"`, and the remaining declared adapters (`roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) share the same deterministic `semantic` surface (`line_mode = true`).
