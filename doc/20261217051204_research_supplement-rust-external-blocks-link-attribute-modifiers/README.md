# Rust Reference: External Blocks #[link(...)] Attribute, Kinds & Modifiers

- **Programme**: Spec-gen producer programme (`#20785`)
- **Story / Cells**: `#21513` -- Track D (`D376`-`D378`), Batch `21513-b284`
- **Primary Source**: https://doc.rust-lang.org/reference/items/external-blocks.html

## 1. Role of the `#[link(...)]` Attribute on External Blocks

In Rust, external blocks (`extern "ABI" { ... }`) declare foreign functions and statics implemented outside the current crate. The `#[link(...)]` attribute attaches native library linking metadata directly to an `extern` block so `rustc` passes the appropriate library arguments to the platform linker (or embeds WebAssembly import module metadata).

Key recognized keys inside `#[link(...)]`:

- `name = "..."`: Native library name to link.
- `kind = "..."`: Library linkage kind (`dylib`, `static`, `framework`, `raw-dylib`, etc.) with optional comma-separated `+`/`-` modifiers.
- `wasm_import_module = "..."`: Specifies the WebAssembly import module name for `wasm32`/`wasm64` targets.
- `import_name_type = "..."`: Controls symbol name decoration on Windows `raw-dylib` imports (`decorated`, `noprefix`, `undecorated`).

## 2. Linking Modifiers (`+` / `-`)

Modifiers refine how `rustc` and the system linker resolve and bundle native libraries when appended to `kind` (for example `kind = "static"` with `+whole-archive` or `+verbatim`):

| Modifier         | Effect                                                                                                                                                      |
| ---------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `+whole-archive` | Instructs the linker to include all object files from a static library archive rather than discarding unreferenced archive members.                         |
| `+verbatim`      | Instructs `rustc` not to add target-specific library prefixes or suffixes (such as `lib` or `.a`/`.so`/`.lib`) when passing the library name to the linker. |

## 3. Windows `import_name_type` Decoration Modes

When linking Windows DLL symbols via `import_name_type`, the Rust Reference defines three decoration modes:

- **`decorated`**: The function name is fully decorated using the MSVC toolchain format.
- **`noprefix`**: The function name is decorated using the MSVC toolchain format, but skipping the leading `?`, `@`, or optional `_`.
- **`undecorated`**: The function name is emitted without MSVC name decoration.

## 4. Operational & Spec-Gen Takeaways

- **Structured key-value syntax**: `#[link(...)]` requires named key-value arguments (`name = "..."`, `kind = "..."`); bare shorthand forms like `#[link = "dl"]` are rejected by modern `rustc`.
- **Linker determinism**: Using `+verbatim` avoids platform-specific filename mangling mismatches when linking prebuilt libraries with non-standard filenames, while `+whole-archive` prevents the linker from stripping static initializers or registration symbols that are not directly referenced from Rust code.
- **Cross-target portability**: Because `import_name_type` is MSVC/Windows-specific and `wasm_import_module` is WebAssembly-specific, multi-target FFI crates should guard target-specific `#[link(...)]` attributes with `#[cfg_attr(...)]`.
