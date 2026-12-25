# Note — Reproducible `cargo install`: `--locked`, `--root`, `.crates2.json` (#25762)

Refs #25762, #21513. Primary source: Cargo book, `cargo install`
(https://doc.rust-lang.org/cargo/commands/cargo-install.html).

## `--locked` and `--root`

- `--locked`: build with the exact dependency versions in the crate's
  published `Cargo.lock` instead of re-resolving to the newest compatible
  versions. Without it, two installs a week apart can silently pick
  different transitive deps. It matters whenever the binary must be
  reproducible or auditable (CI, fleet images); it can also _fail_ the
  install if the published lockfile references yanked/incompatible versions
  — that failure is the point: it surfaces drift instead of hiding it.
- `--root <dir>`: install into `<dir>/bin` instead of `$CARGO_HOME`
  (`~/.cargo`). Matters for: per-project tool dirs, CI caches keyed by
  tool+version, multiple versions side by side, and keeping fleet tooling
  out of a developer's personal cargo home. The tracking file (below) lives
  under the root, so roots are independent install universes.
- Source forms: crates.io (`cargo install ripgrep`), git
  (`cargo install --git <url> --rev <sha>` — pin `--rev`/`--tag`, never a
  moving branch, for reproducibility), local path (`--path .`).

## `.crates2.json` tracking

Each install root records binary-crate metadata in `$CARGO_HOME/.crates2.json`
(and the legacy `.crates.toml`): for every installed crate, its version,
source (registry/git/path + revision), the binaries it installed, and the
features/profile used. Cargo consults it to:

- **Reinstall/update:** `cargo install <crate>` again compares against the
  recorded version/source; `--force` overrides the "already installed"
  short-circuit. There is no `cargo update` for binaries — reinstalling is
  the update path.
- **Uninstall:** `cargo uninstall <crate>` removes exactly the recorded
  binaries and the tracking entry.

What breaks outside cargo:

- **Moved/renamed binary:** cargo still believes it owns the old path;
  uninstall removes nothing (or errors), and a reinstall may skip because
  the tracking entry says "installed" while the binary is gone from `bin/`.
  Fix: `cargo install --force`, or delete the stale entry by uninstalling
  then reinstalling.
- **Deleted binary, entry remains:** same short-circuit trap; `--force` is
  the reliable recovery.
- **Hand-copied binary into `bin/`:** untracked; cargo will happily
  overwrite it on install and never remove it on uninstall. Name collisions
  between tracked and untracked binaries are silent.
- **Editing `.crates2.json` by hand:** unsupported; malformed JSON breaks
  every subsequent install/uninstall in that root.

## Recommended forms

Fleet/CI (reproducible, isolated, cacheable):

```sh
cargo install --locked --root "$TOOL_ROOT" --version <exact> <crate>
# git-sourced:
cargo install --locked --root "$TOOL_ROOT" --git <url> --rev <full-sha> <crate>
```

Local developer install (convenience over reproducibility):

```sh
cargo install <crate>            # newest compatible deps, ~/.cargo/bin
cargo install --locked <crate>   # if the tool is version-sensitive
```

Trade-off: `--locked` + exact `--version`/`--rev` + dedicated `--root` makes
installs bit-for-bit repeatable and removable as a unit, at the cost of
explicit version bumps; the bare form always gets the newest build but can
change under you between machines and days.
