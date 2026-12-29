# Research Supplement: Cargo `cargo doc` vs `cargo rustdoc` -- Artifact Persistence & Flag Forwarding

- **Batch**: `21513-b155` (`code-producer-seat`)
- **Track / Cells**: Track I (`I202`-`I204`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes The Cargo Book references for [`cargo-doc(1)`](https://doc.rust-lang.org/cargo/commands/cargo-doc.html) and [`cargo-rustdoc(1)`](https://doc.rust-lang.org/cargo/commands/cargo-rustdoc.html), covering dependency documentation scope, cumulative `target/doc` directory persistence, single-target flag forwarding, and `RUSTDOCFLAGS` / `build.rustdocflags`.

## 2. `cargo doc` Scope and Cumulative `target/doc` Persistence (`I202`)

- **Default scope**: `cargo doc` builds documentation for the local package **and all of its dependencies**, writing output into `target/doc` in `rustdoc`'s standard HTML layout.
- **Cumulative output hazard**: Cargo explicitly preserves existing files in `target/doc` across separate `cargo doc` invocations. Removed modules, renamed crates, or old feature-gated items can linger as stale HTML files in `target/doc` (breaking doc deployments or hiding broken intra-doc links) unless cleared explicitly with `cargo clean --doc`.

## 3. `cargo rustdoc` Single-Target Flag Forwarding (`I203`)

- **Target-only scope**: Unlike `cargo doc`, `cargo rustdoc [options] [-- args]` documents only the selected target of the current (or `-p`) package and does **not** document dependencies.
- **Single-target requirement**: When custom `rustdoc` flags are passed after `--`, `cargo rustdoc` requires that **exactly one target** is being documented. Packages containing both a library and binaries (or multiple binaries) must pass a target filter such as `--lib` or `--bin <name>`, or the command fails.
- **Preserved Cargo flags**: Cargo still unconditionally passes `-L`, `--extern`, and `--crate-type` to `rustdoc`, appending the user's `-- args` afterward.

## 4. Workspace-Wide Flags via `RUSTDOCFLAGS` and `build.rustdocflags` (`I204`)

- Because `cargo rustdoc -- <args>` applies only to a single target (and skips dependencies), CI gates that need uniform `rustdoc` checks across an entire workspace (such as `-D warnings` or `-D rustdoc::broken_intra_doc_links`) should set the `RUSTDOCFLAGS` environment variable or `build.rustdocflags` in `.cargo/config.toml` and invoke `cargo doc --no-deps --workspace`.

## 5. Actionable Engineering & Lint Takeaways

1. **Run `cargo clean --doc` before publishing static documentation bundles**: Prevent stale HTML from deleted modules or renamed crates surviving in `target/doc`.
2. **Use `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --workspace` for CI doc-lint gates**: Avoid single-target limitations of `cargo rustdoc -- ...` on multi-target workspaces.
3. **Pass explicit `--lib` / `--bin <name>` whenever invoking `cargo rustdoc -- <args>`**: Prevent ambiguous-target failures when new binaries are added to a crate.

## 6. References

- [The Cargo Book: cargo-doc(1)](https://doc.rust-lang.org/cargo/commands/cargo-doc.html)
- [The Cargo Book: cargo-rustdoc(1)](https://doc.rust-lang.org/cargo/commands/cargo-rustdoc.html)
