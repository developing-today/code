# Cargo `config-include`: Modular `.cargo/config.toml` Composition, Optional Includes, and Precedence

- **Track / Matrix Cells**: Track I (`I358`-`I360`)
- **Batch**: `21513-b272` (`code-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - [The Cargo Book -- Configuration Reference](https://doc.rust-lang.org/cargo/reference/config.html)
  - [Rust Release Notes -- Stabilize config include key](https://doc.rust-lang.org/releases.html)

## 1. Purpose and Syntax

Cargo's stabilized top-level `include` key in `.cargo/config.toml` allows projects and toolchains to compose configuration across multiple TOML files rather than duplicating settings or stuffing every environment override into one file.

`include` accepts either string paths (resolved relative to the containing config file) or inline tables supporting optional files:

```toml
include = [
  "common.toml",
  { path = "local-override.toml", optional = true },
]
```

| Field      | Type    | Default    | Semantics                                                                               |
| ---------- | ------- | ---------- | --------------------------------------------------------------------------------------- |
| `path`     | string  | (required) | Path to the included config file, relative to the current config file.                  |
| `optional` | boolean | `false`    | When `true`, a missing file is silently skipped instead of raising a config load error. |

## 2. Recursive Resolution and Merge Precedence

Cargo loads and merges included files in deterministic order:

1. Included files listed in `include` are loaded **first**, evaluated **left to right**, with later entries taking precedence over earlier entries.
2. If an included file itself contains an `include` key, Cargo recurses depth-first before merging that file's own keys.
3. Finally, the containing `.cargo/config.toml` file's own values are merged on top of its included files.
4. Normal hierarchical directory discovery (current directory upward to `/` plus `$CARGO_HOME/config.toml`) continues to apply around each discovered config file.

## 3. Repository Layout Best Practices

- Place `include` at the top of `.cargo/config.toml` with one entry per line for clean version-control diffs.
- Store shared or optional included config files alongside the discovered `.cargo/config.toml` (for example under `.cargo/` or a sibling `.config/` directory at the same project root) to avoid surprising relative path resolution across nested workspaces.
- Use `{ path = "local.toml", optional = true }` paired with `.gitignore` to let developers opt into local linker or cache overrides without dirtying tracked workspace config.
  | Field | Type | Default | Semantics |
  |---|---|---|---|
  | `path` | string | (required) | Path to the included config file, relative to the current config file. |
  | `optional` | boolean | `false` | When `true`, a missing file is silently skipped instead of raising a config load error. |
