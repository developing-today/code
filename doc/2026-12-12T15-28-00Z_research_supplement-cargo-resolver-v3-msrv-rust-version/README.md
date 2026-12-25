# Track I Supplement (I85-I87): Cargo Resolver v3 & MSRV-Aware Dependency Resolution

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track I (Build Systems, Toolchains & Supply Chain) -- `I85`, `I86`, `I87`
- **Created**: 2026-12-12T15:28:00Z

## 1. Scope & Motivation

Maintaining a Minimum Supported Rust Version (MSRV) in Cargo projects has
historically been fragile: even when a crate declares `package.rust-version` in
`Cargo.toml`, Cargo's older resolvers (`resolver = "1"` and `"2"`) selected the
newest SemVer-compatible dependency versions regardless of their `rust-version`,
silently breaking MSRV builds whenever a transitive crate bumped its toolchain
requirement. Cargo's **resolver v3** (default in Rust Edition 2024, available
since Rust 1.84) makes dependency resolution MSRV-aware via the `fallback`
policy.

## 2. Cargo Resolver Versions & `incompatible-rust-versions` (`I85`)

| Resolver Version     | Default Edition / MSRV            | Key Behavior Change                                                                                              |
| -------------------- | --------------------------------- | ---------------------------------------------------------------------------------------------------------------- |
| **`resolver = "1"`** | Edition 2015/2018 default         | Classic feature unification across build/dev/target deps; ignores dependency `rust-version`                      |
| **`resolver = "2"`** | Edition 2021 default (Rust 1.51+) | Target- and dev/build-aware feature unification; still defaults `resolver.incompatible-rust-versions` to `allow` |
| **`resolver = "3"`** | Edition 2024 default (Rust 1.84+) | Switches `resolver.incompatible-rust-versions` default from `allow` to **`fallback`**                            |

How `fallback` works:

- When resolving dependencies, Cargo prefers the highest SemVer-compatible
  version whose `package.rust-version` is **less than or equal to** the
  workspace/package's `rust-version` (or active toolchain if unset).
- If **no** version satisfies both the SemVer requirement and the `rust-version`
  constraint, `fallback` falls back to selecting a `rust-version`-incompatible
  version rather than failing resolution outright.
- Overrides: `--ignore-rust-version`, bumping the explicit version requirement
  past all MSRV-compatible releases, `cargo update --precise`, or setting
  `CARGO_RESOLVER_INCOMPATIBLE_RUST_VERSIONS=allow`.

## 3. `package.rust-version` Rules & Workspace Behavior (`I86`)

- **Bare Version Syntax**: `rust-version = "1.84"` must be a bare version
  number (no SemVer operators like `^` or `>=` and no pre-release suffixes;
  compiler suffixes such as `-nightly` are ignored during checks).
- **Direct Diagnostics**: Compiling on an older toolchain immediately reports a
  clear `rust-version` error across all Cargo targets (binaries, tests,
  examples, benches) instead of opaque syntax or stdlib errors.
- **Workspace Root Precedence**: Virtual workspaces do not inherit `edition`
  from member crates -- explicitly declare `resolver = "3"` under `[workspace]`
  in the root `Cargo.toml` so all members get MSRV-aware resolution. Note that
  a single workspace member with a lower `rust-version` can pull a shared
  dependency down to an older compatible version across the workspace.

## 4. CI Verification & Maintenance Checklist (`I87`)

- **Test Both MSRV and Latest Stable in CI**: Run `cargo check` / `cargo test`
  on your declared `rust-version` toolchain (and verify with `cargo clippy`'s
  `incompatible_msrv` lint) so stdlib additions do not slip past a newer local
  compiler.
- **Test `CARGO_RESOLVER_INCOMPATIBLE_RUST_VERSIONS=allow` on Latest**: In CI
  jobs targeting latest stable, explicitly testing with `allow` ensures your
  crate also builds cleanly against newer dependency releases that downstream
  users on newer toolchains will resolve.
- **Use `cargo add` for MSRV-Safe Additions**: Modern `cargo add` automatically
  selects the latest version compatible with your declared `rust-version` and
  warns when a newer release exists.

## 5. Primary References

- The Cargo Book -- Dependency Resolution (`resolver = "3"` & Rust version `fallback`):
  https://doc.rust-lang.org/cargo/reference/resolver.html
- The Cargo Book -- `rust-version` Field & Support Expectations:
  https://doc.rust-lang.org/cargo/reference/rust-version.html
- The Cargo Book -- Configuration (`resolver.incompatible-rust-versions`):
  https://doc.rust-lang.org/cargo/reference/config.html
  | Resolver Version | Default Edition / MSRV | Key Behavior Change |
  | --- | --- | --- |
  | **`resolver = "1"`** | Edition 2015/2018 default | Classic feature unification across build/dev/target deps; ignores dependency `rust-version` |
  | **`resolver = "3"`** | Edition 2024 default (Rust 1.84+) | Switches `resolver.incompatible-rust-versions` default from `allow` to **`fallback`** |
