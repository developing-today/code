# Cargo `cargo pkgid`: Fully Qualified Package ID Specifications

- **Track / Cells**: Track I (`I262`, `I263`, `I264`)
- **Batch**: `21513-b200` (`offset-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Purpose and Disambiguation Rules

`cargo pkgid [options] [spec]` prints the **fully qualified Package ID specification** (combining source URL, package name, and version) for a workspace package or dependency in the resolved dependency graph:

- **Default behavior**: Invoking `cargo pkgid` with no `spec` argument prints the Package ID specifier for the current local package.
- **Unambiguous partial matching**: Callers may supply a concise partial `spec` as long as it uniquely identifies one package in the dependency graph; Cargo exits with an error if multiple versions or sources match.
- **Lockfile prerequisite**: Because resolution reads the resolved dependency graph, `cargo pkgid` requires an available `Cargo.lock` and fetched dependencies.

## 2. Specifier Forms and Ecosystem Interoperability

Accepted `spec` forms scale from shortest to fully qualified:

1. `name` (e.g., `bitflags`)
2. `name@version` (e.g., `bitflags@1.0.4`)
3. `url` (e.g., `https://github.com/rust-lang/cargo`)
4. `url#version` (e.g., `https://github.com/rust-lang/cargo#0.33.0`)
5. `url#name` (e.g., `https://github.com/rust-lang/crates.io-index#bitflags`)
6. `url#name@version` (e.g., `https://github.com/rust-lang/cargo#crates-io@0.21.0`)

The emitted Package ID specifier matches the exact identifier format used by `cargo metadata`, Cargo JSON compiler/build messages, and `-p <spec>` flags across Cargo subcommands, making `cargo pkgid` a reliable bridge for scripting dependency inspections and selective workspace builds.

## 3. Primary Sources

- The Cargo Book -- `cargo pkgid`: https://doc.rust-lang.org/cargo/commands/cargo-pkgid.html
