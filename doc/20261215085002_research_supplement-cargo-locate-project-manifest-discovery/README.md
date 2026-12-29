# Cargo `cargo locate-project`: Manifest and Workspace Root Discovery

- **Track / Cells**: Track I (`I259`, `I260`, `I261`)
- **Batch**: `21513-b198` (`offset-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Upward Discovery and Workspace Resolution

`cargo locate-project` prints the absolute path to a project's `Cargo.toml` manifest by searching upward from the current working directory:

- **Default (member manifest)**: When invoked inside a workspace member directory, `cargo locate-project` returns that member's `Cargo.toml`, not the workspace root.
- **`--workspace`**: Resolves the `Cargo.toml` at the **workspace root** instead of the current member, either by continuing upward traversal or by following the member manifest's `package.workspace` field.
- **`--manifest-path <path>`**: Overrides upward directory search with an explicit manifest path.

## 2. Output Formats for Tooling and Shell Scripts

- **`--message-format json` (default)**: Emits a JSON object on stdout containing the resolved path under the `"root"` key (e.g., `{"root":"/path/to/Cargo.toml"}`).
- **`--message-format plain`**: Emits only the raw manifest path string with no JSON wrapper, avoiding `jq` or JSON parsing dependencies in shell scripts and CI hooks.
- Supports standard Cargo display and configuration overrides (`-q`/`--quiet`, `-v`/`--verbose`, `--color`, `--config KEY=VALUE`).

## 3. Primary Sources

- The Cargo Book -- `cargo locate-project`: https://doc.rust-lang.org/cargo/commands/cargo-locate-project.html
