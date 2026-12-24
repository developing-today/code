# Research Supplement: Cargo `cargo yank` -- Registry Index Lifecycle & Reproducibility

- **Batch**: `21513-b178` (`offset-producer-seat`)
- **Track / Cells**: Track I (`I232`-`I234`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [The Cargo Book: `cargo yank`](https://doc.rust-lang.org/cargo/commands/cargo-yank.html) and [The Cargo Book: Publishing on crates.io](https://doc.rust-lang.org/cargo/reference/publishing.html), covering how yanking alters registry index visibility without breaking existing `Cargo.lock` builds, reversible `--undo` operations, and incident-response boundaries.

## 2. Registry Index Semantics & `Cargo.lock` Preservation (`I232`)

- **Command forms**: Maintainers remove a version from new dependency resolution via `cargo yank crate@version` or `cargo yank --version <ver> [crate]` (requiring authentication via `--token` or `cargo login`) and can reverse the action with `cargo yank --undo`.
- **Does NOT delete crate archives**: Yanking marks a version as yanked in the registry index so fresh builds without a lockfile will not select it, but the crate tarball remains downloadable via direct links and any project with an existing `Cargo.lock` referencing that version continues to build without breakage.
- **Exact-pin resolution failures**: If a downstream manifest pins a yanked version with no compatible non-yanked alternative (for example, `=1.5.0`), fresh lockfile resolution fails with a version-selection error.

## 3. SemVer Patch-Before-Yank Best Practice (`I233`)

- **Avoid breaking downstream ranges**: Before yanking a broken release such as `1.5.0`, publish a SemVer-compatible patch release (such as `1.5.1`) first. Downstream crates depending on `"1.5"` can then resolve `1.5.1` seamlessly once `1.5.0` is yanked.
- **When to prefer RustSec over yanking**: For security vulnerabilities where downstream consumers may still rely on older minor lines, filing a RustSec advisory is often less disruptive to the ecosystem than yanking widely pinned versions.

## 4. Incident-Response & Removal Boundaries (`I234`)

- **Accidental API tokens or private keys**: Because yanking never deletes published crate tarballs from registry storage or mirrors, immediately revoke and rotate any accidentally published API tokens or private keys rather than relying on `cargo yank`.
- **Copyright, licensing, or PII takedowns**: Removing archive data for legal or privacy reasons cannot be done via `cargo yank`; maintainers must contact the registry operators directly (`help@crates.io` for crates.io).

## 5. Actionable Engineering Takeaways

1. **Always publish a fixed patch version before yanking a broken release**: Keeps SemVer-range consumers resolving cleanly without manual lockfile intervention.
2. **Treat `crates.io` publications as permanent archives**: Run `cargo package --list` before `cargo publish`, and revoke/rotate leaked API tokens or private keys immediately if an accidental publish occurs.
3. **Use `cargo yank --undo` to recover from premature yanks**: Restores index visibility without re-uploading a version number (which crates.io forbids).

## 6. References

- [The Cargo Book: `cargo yank`](https://doc.rust-lang.org/cargo/commands/cargo-yank.html)
- [The Cargo Book: Publishing on crates.io](https://doc.rust-lang.org/cargo/reference/publishing.html)
