# `rustc` Unstable Flag: `-Z osx-rpath-install-name`

- **Tracking**: Refs #21513, Refs #18437, Refs #20785
- **Batch / Cells**: `21513-b553` / Track I (`I733-I735`)
- **Primary Source**:
  - [`rust-lang/rust#142646` -- `rustc` `-Z help` unstable options listing](https://github.com/rust-lang/rust/issues/142646)

## 1. Flag Definition and Default Behavior

In nightly `rustc`, the unstable compiler flag `-Z osx-rpath-install-name=<bool>` controls whether `rustc` passes `-install_name @rpath/...` to the macOS (`ld64`) linker when producing dynamic libraries (`dylib` / `cdylib`):

- **CLI Documentation (`rustc -Z help`)**:
  - `-Z osx-rpath-install-name=val -- pass -install_name @rpath/... to the macOS linker (default: no)`
- **Default**: `no` (`false`).

## 2. Mach-O Dynamic Linking Context

On macOS / Darwin targets, every Mach-O dynamic library records an `LC_ID_DYLIB` install name at link time. When another binary links against that dynamic library, `ld64` copies the library's recorded install name into the dependent binary's `LC_LOAD_DYLIB` load command, which `dyld` uses at runtime to locate the library:

- **Without `@rpath` install name (`default: no`)**: The linker embeds a build-path or non-`@rpath` install name unless overridden manually via linker arguments (for example, `-C link-arg=-Wl,-install_name,@rpath/libfoo.dylib`) or post-processed with `install_name_tool -id`.
- **With `-Z osx-rpath-install-name=yes`**: `rustc` automatically instructs the macOS linker to set `-install_name @rpath/<libname>`, making the resulting dynamic library relocatable inside app bundles, frameworks, or Nix/Homebrew-style store layouts provided the loading executable supplies an appropriate `LC_RPATH` entry (such as `@executable_path/../lib` or `@loader_path`).

## 3. Build & Packaging Implications

- **Unstable Gate**: Because `-Z osx-rpath-install-name` is a nightly `-Z` option, stable builds that need `@rpath` install names on macOS must either pass explicit `-C link-arg=-Wl,-install_name,@rpath/...` flags or run `install_name_tool` during packaging.
- **Paired `LC_RPATH` Requirement**: Setting `@rpath/...` on a library alone is insufficient for runtime loading; consuming executables must also embed matching `LC_RPATH` search paths so `dyld` resolves the `@rpath` token without relying on `DYLD_LIBRARY_PATH` (which System Integrity Protection strips for hardened/system binaries).
