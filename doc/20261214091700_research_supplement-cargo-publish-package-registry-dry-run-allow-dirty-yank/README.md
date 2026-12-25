# Research Supplement: Cargo `cargo publish` -- Packaging, Verification & Registry Immutability

- **Batch**: `21513-b151` (`code-producer-seat`)
- **Track / Cells**: Track I (`I196`-`I198`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [`cargo-publish(1)` in The Cargo Book](https://doc.rust-lang.org/cargo/commands/cargo-publish.html) ([Publishing Commands](https://doc.rust-lang.org/cargo/commands/publishing-commands.html)), covering manifest `package.publish` guards, packaging verification (`--dry-run`, `--no-verify`, `--allow-dirty`), registry index polling timeouts, and the immutability model (`cargo yank`).

## 2. Publish Pipeline and Manifest Guards (`I196`)

`cargo publish` executes a strict multi-stage pipeline before uploading a compressed `.crate` archive to a registry (default `https://crates.io`):

1. **Manifest guard (`package.publish`)**: Checks `package.publish` in `Cargo.toml`. Setting `publish = false` blocks accidental publication of internal crates; setting `publish = ["my-private-registry"]` restricts publication to named registries (and lets `cargo publish` target that single registry automatically when `--registry` is omitted).
2. **Packaging & VCS cleanliness (`cargo-package`)**: Assembles the `.crate` tarball and aborts if the VCS working tree has uncommitted changes unless `--allow-dirty` is explicitly passed.
3. **Standalone build verification**: Extracts the generated `.crate` tarball into a clean directory and compiles it to verify that `include`/`exclude` globs did not drop required source, build-script, or asset files (skipped only if `--no-verify` is passed).
4. **Upload & index polling**: Authenticates via `cargo login` or environment/config token (`registry.token` / `registries.<name>.token` -- referenced by env var name, never committed to VCS), uploads the tarball, and polls the registry index until the published version appears. Note that an index-polling timeout on the client does **not** roll back or cancel an already-accepted upload.

## 3. Flag Hazards in Release Automation (`I197`)

- **`--dry-run`**: Runs every check (manifest validation, VCS cleanliness, `.crate` assembly, and standalone compilation verification) without uploading. Ideal as a mandatory PR/release-prep CI gate.
- **`--no-verify`**: Bypasses standalone `.crate` build verification. Using `--no-verify` in CI can publish broken crates that depend on un-included workspace files or relative paths outside the package root.
- **`--allow-dirty`**: Permits packaging uncommitted/untracked changes. In automated release pipelines, `--allow-dirty` risks publishing unreviewed local edits or generated artifacts that do not match the signed Git release tag.

## 4. Immutability and `cargo yank` (`I198`)

Published crate versions on `crates.io` are **permanent and immutable** -- a version number can never be overwritten or deleted once accepted. `cargo yank` marks a version as yanked in the index so new `Cargo.lock` resolutions will not select it, while existing `Cargo.lock` files pinning that version continue to build.

## 5. Actionable Engineering & Lint Takeaways

1. **Require `publish = false` on all internal/non-public workspace crates**: Prevent accidental leakage of private workspace members to `crates.io`.
2. **Gate releases with `cargo publish --dry-run` and forbid `--no-verify` / `--allow-dirty` in release CI**: Ensure every published `.crate` matches a clean tagged commit and compiles standalone.
3. **Treat index-polling timeouts as idempotent check-then-retry**: Never blindly bump versions or re-run mutating scripts before verifying whether the registry already accepted the upload.

## 6. References

- [The Cargo Book: cargo-publish(1)](https://doc.rust-lang.org/cargo/commands/cargo-publish.html)
- [The Cargo Book: Publishing Commands](https://doc.rust-lang.org/cargo/commands/publishing-commands.html)
