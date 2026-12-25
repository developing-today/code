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

Type `challenge` (or `play`) on the terminal, or `help` for the full
command list, to start a deterministic 6-round challenge over this desk's
own rules: double checkout, wrong-borrower return, unknown-code check
order, borrower-free sharing, duplicate-loan snapshot rejection, and a
combined checkout/return sequence. The prompts are fixed hypotheticals
about the sample catalog; they never read live loans, and checking items
in and out keeps working during a run without moving the round.

Answer with `answer <n>` or a bare `1`-`4`. A correct answer banks
`75 + 25 * round`, plus 10 per current streak, minus 20 per hint used
that round (`hint`, at most 3 staged hints per round). A wrong answer
costs 10 points, resets the streak, and costs one of 3 lives; the round
is retried, and `DANGER` warns on the last life. Clear all 6 rounds to
win, or lose all 3 lives for game over; either ending shows the final
score and a grade (S/A/B/C/D). `next` or `restart` starts again after an
ending, `restart` also resets mid-run, and `quit` leaves the challenge.
During or after a run the desk and terminal show a HUD and the button row
`[Challenge] [Hint] [Next] [Quit] [Help]` (with Answer 1-4 actions while
playing), so the default-controls deck, text box and terminal all drive
the same commands. While the challenge is idle the desk, terminal,
records and snapshot are exactly as before; the `glance` preview and
`csv` output never show the challenge or any borrower code.

## Continue from a saved desk

A host can save the guest's v1 loan snapshot and hand it to a compatible
guest. This private snapshot includes borrower codes, and it also carries
the challenge state while a run is active or finished; snapshots saved
before the challenge existed restore with the challenge off. The tested handoff
opens a fresh browser Wasm guest from a Plaza snapshot, and a fresh Plaza
guest from a browser snapshot. A repeat checkout or return does not
create a second change. This verifies guest portability, not automatic
host backups or synchronization between concurrently edited desks.

A typed code identifies a sample record. It does not authenticate a
borrower or grant access. Offline conflict resolution, QR/NFC readers
and physical-hardware checks remain separate work under
[issue #22588](https://github.com/developing-today/code/issues/22588).

## Hosts and checks

Run from this directory inside the pinned ID Nix development environment:

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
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
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`core/App.roc` returns `wants = |_model| "{}"` and includes 11 inline `expect` tests)
