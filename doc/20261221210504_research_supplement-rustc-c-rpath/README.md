# Research Supplement: `rustc -C rpath` Codegen Option

- **Batch / Cell**: `21513-b508` / Track I (`I673-I675`)
- **Primary Reference**: The rustc book -- Codegen Options (`-C rpath`) (`https://doc.rust-lang.org/rustc/codegen-options/index.html#rpath`) and Cargo `profile.<name>.rpath` (`https://doc.rust-lang.org/cargo/reference/profiles.html#rpath`)
- **Related Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Flag Definition and Default Behavior

`-C rpath` (`-C rpath=yes|no`, default `no`) controls whether `rustc` passes runtime library search-path flags (`-Wl,-rpath,...`) to the system linker when producing executables or shared libraries that dynamically link Rust `dylib` crates (for example when building with `-C prefer-dynamic` or linking against `libstd-*.so` / custom `crate-type = ["dylib"]` dependencies).

- **Default (`no`)**: No rpath entries are embedded automatically; the OS dynamic loader (`ld-linux.so`, `dyld`) resolves shared libraries using system default paths (`/lib`, `/usr/lib`) and `LD_LIBRARY_PATH` / `DYLD_LIBRARY_PATH`.
- **Enabled (`-C rpath=yes`)**: `rustc` computes relative paths from the output artifact to each dynamically linked Rust dependency directory and embeds platform-specific rpath tokens:
  - **ELF (Linux / BSD)**: `$ORIGIN/<relative-dir>` (typically emitted as `DT_RUNPATH` with modern `--enable-new-dtags`, or `DT_RPATH` on older linkers).
  - **Mach-O (macOS)**: `@loader_path/<relative-dir>` via `LC_RPATH`.

## 2. Dynamic Loader Precedence (`DT_RPATH` vs `DT_RUNPATH`)

On ELF systems, search precedence differs critically between `DT_RPATH` and `DT_RUNPATH`:

- **`DT_RPATH`** (legacy, when `--disable-new-dtags` is active): Searched **before** `LD_LIBRARY_PATH`, making it impossible for operators to override libraries via environment variables.
- **`DT_RUNPATH`** (modern default): Searched **after** `LD_LIBRARY_PATH` and **before** `/etc/ld.so.cache`, allowing runtime overrides while still making standalone binaries relocatable without wrapper scripts.

## 3. Security and Distribution Considerations

- **Setuid / `AT_SECURE` binaries**: On Linux, glibc's dynamic loader ignores `$ORIGIN` in `DT_RPATH`/`DT_RUNPATH` for privileged (`setuid`/`setgid`/file-capability) executables to prevent unprivileged library injection via hardlinks or symlinks.
- **Linux distro packaging**: Distribution packagers (Debian, Fedora, Arch) generally forbid arbitrary build-directory `$ORIGIN` rpaths in installed `/usr/bin` binaries (flagged by `chrpath`/`rpmlint`), preferring static linking for Rust crates or standard `/usr/lib` installation.
- **Verification**: Inspect embedded paths with `readelf -d <binary> | grep -E 'RPATH|RUNPATH'` on Linux or `otool -l <binary> | grep -A2 LC_RPATH` on macOS.
