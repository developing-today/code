# Research Supplement: Cargo `cargo clean` -- Scoped Artifact Cleanup & `--dry-run`

- **Batch**: `21513-b173` (`code-producer-seat`)
- **Track / Cells**: Track I (`I226`-`I228`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [The Cargo Book: `cargo-clean(1)`](https://doc.rust-lang.org/cargo/commands/cargo-clean.html), covering how `cargo clean` removes generated artifacts from the target directory, how to restrict deletion to specific packages, profiles, docs, or target triples without wiping an entire workspace cache, and how `--dry-run` safely previews deletions.

## 2. Full Wipe vs Package & Documentation Scoping (`I226`)

- **Default behavior**: Invoking `cargo clean` with no scoping options deletes the entire `target` directory (workspace root `target/` by default, or the directory specified via `--target-dir`, `CARGO_TARGET_DIR`, or `build.target-dir`), including all dependencies and profiles.
- **Scoped cleanup**:
  - `-p <spec>` / `--package <spec>` (repeatable, `cargo-pkgid(1)` format): Removes artifacts only for the specified package(s) rather than all workspace dependencies.
  - `--doc`: Removes only the generated `doc` directory inside the target directory, leaving compiled binaries and incremental crates intact.

## 3. Profile & Cross-Compilation Target Filtering (`I227`)

- **Profile-scoped deletion**: Pass `--release` to delete only `release` artifacts, or `--profile <name>` to delete only artifacts for a specific custom or built-in profile directory. (Note: Cargo disallows combining `--release` or `--debug` together with `--profile`.)
- **Target-triple scoping (`--target <tuple>`)**: Repeatable flag restricting cleanup to specific target architectures (e.g., `<arch><sub>-<vendor>-<sys>-<abi>`, a custom target JSON path, or the special `"host-tuple"` placeholder substituted with the host's target triple). Because passing `--target` places artifacts in a separate `target/<triple>/` directory tree, scoping cleanup by `--target` preserves host or sibling cross-build caches.

## 4. Safe Previewing with `--dry-run` (`I228`)

- **Non-destructive inspection**: `cargo clean --dry-run` prints a summary of what would be removed without deleting any files; combining `--dry-run --verbose` lists every individual file and directory slated for deletion.
- **Deterministic CI metadata**: Supports `--locked`, `--offline`, and `-C <PATH>` so cleanup scripts in air-gapped or strict CI environments do not unexpectedly touch the network or mutate `Cargo.lock`.

## 5. Actionable Engineering Takeaways

1. **Use `cargo clean -p <crate>` or `cargo clean --doc` during local iteration**: Reclaims disk space or forces a fresh crate rebuild without paying a full dependency-tree recompile penalty.
2. **Run `cargo clean --dry-run --verbose` before scripted cache pruning**: Verifies exact deletion scope when combining `--profile`, `--target`, and `--target-dir`.
3. **Pass `--offline` in air-gapped cleanup hooks**: Prevents Cargo from failing on network checks when inspecting workspace manifests before cleaning.

## 6. References

- [The Cargo Book: `cargo-clean(1)`](https://doc.rust-lang.org/cargo/commands/cargo-clean.html)
