# Track I Supplement (I82-I84): Rustup rust-toolchain.toml Pinning & Override Precedence

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track I (Build Systems, Toolchains & Supply Chain) -- `I82`, `I83`, `I84`
- **Created**: 2026-12-12T14:32:00Z

## 1. Scope & Motivation

Unpinned Rust toolchains cause silent CI drift: new lints break `-D warnings`,
clippy rules shift between minor releases, and missing cross-compilation targets
or `rustfmt` components cause contributor-environment mismatches. Checking a
`rust-toolchain.toml` file into the repository root instructs `rustup` to
automatically select and install the exact compiler channel, profile,
components, and compilation targets for every developer and CI runner.

## 2. `rust-toolchain.toml` Schema & Profile Controls (`I82`)

```toml
[toolchain]
channel = "1.84.0"
profile = "minimal"
components = ["rustfmt", "clippy"]
targets = ["wasm32-unknown-unknown"]
```

| Field         | Semantics & Rules                                                                                                 | Best Practice                                                                                              |
| ------------- | ----------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------- |
| `[toolchain]` | Mandatory TOML table header; at least one property must be specified                                              | Always use TOML format (`rust-toolchain.toml`) rather than legacy plain-text `rust-toolchain` files        |
| `channel`     | Release channel or exact version (`"1.84.0"`, `"stable"`, `"nightly-2026-12-01"`); mutually exclusive with `path` | Pin an exact `X.Y.Z` (or dated `nightly-YYYY-MM-DD`) in repo root for reproducible builds                  |
| `path`        | Absolute or relative path to a local custom toolchain; mutually exclusive with `channel`                          | When `path` is set, `components`, `targets`, and `profile` have no effect                                  |
| `profile`     | Component bundle: `"minimal"`, `"default"`, or `"complete"`                                                       | Use `"minimal"` in CI and list only required `components` to cut download size and avoid `rust-docs` bloat |
| `components`  | Explicit list of extra rustup components (`rustfmt`, `clippy`, `rust-src`, `llvm-tools-preview`)                  | Declare exact lint/format tools so local and CI checks match                                               |
| `targets`     | Explicit list of cross-compilation target triples                                                                 | Pin required cross targets so `cargo build --target ...` works without manual `rustup target add`          |

## 3. Rustup Toolchain Selection Precedence (`I83`)

When `rustup` resolves which toolchain executes `rustc` or `cargo`, it applies
a strict precedence order (highest to lowest):

1. **Command-line shorthand**: Explicit `+toolchain` argument (e.g., `cargo +nightly check`).
2. **Environment variable**: `RUSTUP_TOOLCHAIN` environment variable.
3. **Directory override**: Local override registered via `rustup override set` for the current directory or an ancestor.
4. **Toolchain file**: Nearest `rust-toolchain.toml` (or legacy `rust-toolchain`) walking upward from the current working directory to filesystem root.
5. **Default toolchain**: Global default set via `rustup default`.

Operational implication:

- A stale `RUSTUP_TOOLCHAIN` env var in a CI image or a forgotten local
  `rustup override set` silently supersedes the repository's
  `rust-toolchain.toml`. CI workflows should avoid hardcoding
  `RUSTUP_TOOLCHAIN` when a repo pins `rust-toolchain.toml`.

## 4. Reproducibility & CI Hygiene Checklist (`I84`)

- **Prefer `rust-toolchain.toml` Over Legacy `rust-toolchain`**: The legacy
  US-ASCII single-line file cannot declare `profile = "minimal"`, `components`,
  or `targets`.
- **Minimize CI Cold-Start Time**: Pair `profile = "minimal"` with explicit
  `components = ["clippy", "rustfmt"]` so CI does not download `rust-docs` or
  unneeded tools on every runner boot.
- **Align MSRV and Pin**: Keep `Cargo.toml`'s `package.rust-version` at or below
  the pinned `channel` in `rust-toolchain.toml`, and test MSRV explicitly via
  `cargo +<msrv> check` when supporting older compiler versions.

## 5. Primary References

- The rustup book -- Overrides & `rust-toolchain.toml` specification:
  https://rust-lang.github.io/rustup/overrides.html
