# Research Supplement: Cargo `cargo owner` -- Registry Ownership, Teams & Permission Boundaries

- **Batch**: `21513-b180` (`offset-producer-seat`)
- **Track / Cells**: Track I (`I235`-`I237`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [The Cargo Book: `cargo owner`](https://doc.rust-lang.org/cargo/commands/cargo-owner.html) and [The Cargo Book: Publishing on crates.io](https://doc.rust-lang.org/cargo/reference/publishing.html), covering crate owner management subcommands, GitHub team vs individual owner privileges, and registry token scoping.

## 2. Subcommands & Owner Identifiers (`I235`)

- **Core operations**:
  - `cargo owner --list [crate]` (`-l`): lists current owners (defaults to the package name in the current directory if `[crate]` is omitted).
  - `cargo owner --add <login>... [crate]` (`-a`): invites a user or team as an owner.
  - `cargo owner --remove <login>... [crate]` (`-r`): removes a user or team from the owner set.
- **User vs GitHub team syntax**: On crates.io, `<login>` is either a GitHub username (`cargo owner --add alice foo`) or a GitHub team formatted as `github:<org>:<team>` (for example, `cargo owner --add github:rust-lang:owners`).

## 3. Individual vs Team Permission Asymmetry (`I236`)

- **Publishing & yanking**: Both individual owners and GitHub team owners can publish new crate versions and yank existing versions.
- **Owner-set modification**: Only **non-team (individual) owners** can add or remove other owners -- team members cannot unilaterally modify the crate's owner list. Take care when adding individual owners, as any individual owner has full authority to add or remove others.

## 4. Authentication & Multi-Registry Scoping (`I237`)

- **Token resolution order**: `cargo owner` requires authentication via `--token <token>` (highest precedence), environment variables (`CARGO_REGISTRY_TOKEN` for crates.io, or `CARGO_REGISTRIES_<NAME>_TOKEN` for named alternative registries), or the token saved by `cargo login`.
- **Alternative registries**: Target private or corporate registries explicitly with `--registry <name>` (configured in `.cargo/config.toml`) or `--index <url>` so ownership changes never hit crates.io by mistake.

## 5. Actionable Engineering Takeaways

1. **Grant day-to-day publish access via `github:<org>:<team>` rather than adding every contributor as an individual owner**: Centralizes membership lifecycle in GitHub Teams while restricting owner-list mutations to designated individual stewards.
2. **Keep at least two trusted individual owners for continuity**: Prevents bus-factor lockouts since team owners cannot add new individual owners.
3. **Pass `--registry <name>` explicitly in automation targeting private registries**: Prevents accidental owner-list calls against the default `crates-io` registry.

## 6. References

- [The Cargo Book: `cargo owner`](https://doc.rust-lang.org/cargo/commands/cargo-owner.html)
- [The Cargo Book: Publishing on crates.io](https://doc.rust-lang.org/cargo/reference/publishing.html)
