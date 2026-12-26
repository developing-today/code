# Research Supplement: `rustc` Library Search (`-L`) and Native Linking (`-l`) CLI Flags

- **Track / Cells**: Track I (`I427`-`I429`)
- **Batch**: `21513-b324`
- **Issue References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: [Command-line Arguments - The rustc book](https://doc.rust-lang.org/rustc/command-line-arguments.html)

## 1. Library Search Paths (`-L [KIND=]PATH`)

The `-L` flag adds a directory to the compiler's library search path. An optional `KIND` prefix narrows which categories of libraries `rustc` looks for inside `PATH`:

| `KIND`          | Scope                                                                  |
| :-------------- | :--------------------------------------------------------------------- |
| `dependency`    | Search for transitive Rust crate dependencies only.                    |
| `crate`         | Search for direct Rust crate dependencies only.                        |
| `native`        | Search for native libraries (e.g., `.a`, `.so`, `.dylib`, `.lib`).     |
| `framework`     | Search for macOS frameworks only.                                      |
| `all` (default) | Search for **all library kinds in this directory, except frameworks**. |

When `KIND` is omitted (e.g., `-L /path/to/libs`), `rustc` defaults to `all`, which notably **excludes macOS frameworks** unless `-L framework=...` is explicitly passed.

## 2. Native Library Linking (`-l [KIND[:MODIFIERS]=]NAME[:RENAME]`)

The `-l` flag instructs `rustc` to link the generated crate against a native library `NAME`. Supported `KIND` values include:

- **`dylib`**: A native dynamic library (e.g., `.so`, `.dylib`, `.dll`).
- **`static`**: A native static library (such as a `.a` archive).
- **`framework`**: A macOS framework.

When `KIND` is specified, **linking modifiers** can be attached to it (separated by `:`, e.g., `-l static:+whole-archive,-bundle=foo`) to fine-tune how the linker archives, bundles, or resolves symbols from that native dependency.

## 3. Build-System and FFI Takeaways

1. **Explicit `KIND` Prevents Cross-Talk**: Passing `-L native=...` and `-L dependency=...` separately prevents native system directories from shadowing Rust crate artifacts (and vice versa).
2. **macOS Framework Gotcha**: Because `-L all=...` explicitly excludes frameworks, macOS builds linking against system or custom `.framework` bundles must specify `-L framework=<dir>` alongside `-l framework=<Name>`.
3. **Modifier Precision**: Use explicit `-l static:<modifiers>=<name>` when linking C/C++ static archives containing constructor/registration sections that the linker would otherwise dead-strip.
   | `KIND` | Scope |
   | :--- | :--- |
   | `dependency` | Search for transitive Rust crate dependencies only. |
   | `crate` | Search for direct Rust crate dependencies only. |
   | `native` | Search for native libraries (e.g., `.a`, `.so`, `.dylib`, `.lib`). |
   | `framework` | Search for macOS frameworks only. |
