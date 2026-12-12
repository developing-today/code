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

All records are synthetic and kept in the current app session. A typed code
identifies a sample record but does not authenticate a borrower or grant
access. Restart persistence, offline conflict resolution, CSV export, a
public glance card, QR/NFC readers and physical-hardware checks belong to
later slices of [issue #22588](https://github.com/developing-today/code/issues/22588).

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
