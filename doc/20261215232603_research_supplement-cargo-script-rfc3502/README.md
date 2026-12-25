# Cargo Single-File Packages (`cargo-script`, RFC 3424 / RFC 3502)

- **Refs**: `#21513`, `#18437`, `#20785`
- **Track**: Track I (`I298`-`I300`)
- **Batch**: `21513-b227` (`code-producer-seat`)
- **Status**: Additive research supplement (`compiled_by_producer: false`)

## 1. Overview and RFC Evolution

Single-file packages (`cargo-script`) allow a standalone Rust source file to declare dependencies and package metadata inline and execute directly through Cargo without creating a `Cargo.toml` + `src/main.rs` directory tree:

- **RFC 3424 (`3424-cargo-script`)**: Introduced experimental single-file package support in Cargo (tracking issue `rust-lang/cargo#12207`) using an embedded TOML manifest inside a module inner doc-comment (`//!`).
- **RFC 3502 (`3502-cargo-script`)**: Refined the design for stabilization, replacing the doc-comment embedding with Rust **frontmatter** (specified alongside RFC 3503 `3503-frontmatter`) and defining CLI invocation, shebang ergonomics, and implicit manifest defaults.

## 2. Frontmatter Syntax and Manifest Defaults

An embedded manifest lives at the top of a `.rs` (or extensionless) file inside a markdown-style code fence whose infostring starts with `cargo`:

```rust
#!/usr/bin/env cargo
---cargo
[package]
edition = "2024"

[dependencies]
clap = { version = "4.5", features = ["derive"] }
---

fn main() {
    println!("single-file package");
}
```

- **Optional manifest**: A single-file package does not require a frontmatter block if it uses only `std`.
- **Inferred fields**: Cargo synthesizes omitted required fields, including `package.name` derived from the slugified file stem and a single `[[bin]]` target pointing to the file itself.
- **Edition warning**: Cargo warns when `package.edition` is unspecified so scripts do not silently drift across Rust edition boundaries.
- **Introspection**: Because implicit fields can surprise users, `cargo metadata --manifest-path <file>.rs` and `cargo read-manifest --manifest-path <file>.rs` expose the fully resolved manifest.

## 3. CLI Invocation, Disambiguation, and Shebang Portability

- **Standard Cargo subcommands**: Any Cargo command accepting `--manifest-path` accepts a single-file package path (`.rs` or extensionless regular file) in place of `Cargo.toml`.
- **Direct execution (`cargo <file>.rs`)**: Cargo treats a positional argument as a single-file manifest only when it contains a path separator (`/`), ends with `.rs`, or is `Cargo.toml`. Running `./build` invokes a script named `build` without colliding with `cargo build`.
- **Shebang (`#!`) constraint**: Many `env` implementations (such as BusyBox) do not support `env -S` for splitting multiple arguments on a shebang line. Supporting `#!/usr/bin/env cargo` without extra flags keeps scripts portable across Unix environments.

## 4. Build Isolation and Migration Path

- **No leaked `target/` directory**: Unlike multi-file packages, single-file packages place build artifacts in an implementation-defined cache path (e.g., `$CARGO_HOME/target/<hash-of-path>`) rather than polluting the script's directory with a `target/` folder.
- **Workspace avoidance**: Running a prototype single-file package inside an existing repository does not fail due to accidental workspace-member discovery.
- **Graduating to a full package**: Because the embedded frontmatter uses standard `Cargo.toml` TOML schema, migrating a script to a multi-file crate is a direct split into `Cargo.toml` + `src/main.rs` with zero syntax translation.

## 5. Primary Sources

- Rust RFC 3502 (`3502-cargo-script`): https://rust-lang.github.io/rfcs/3502-cargo-script.html
- Rust RFC 3424 (`3424-cargo-script`): https://rust-lang.github.io/rfcs/3424-cargo-script.html
