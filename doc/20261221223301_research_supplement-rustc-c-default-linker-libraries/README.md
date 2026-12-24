# Research Supplement: `rustc -C default-linker-libraries` Codegen Option

- **Primary source**: The `rustc` Book, Chapter "Codegen Options" -- `default-linker-libraries`.
- **Canonical URL**: `https://doc.rust-lang.org/rustc/codegen-options/index.html#default-linker-libraries`
- **Track / Batch**: Track I (`I676-I678`) / `21513-b511`
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Option Semantics and Default Value

The `-C default-linker-libraries[=yes|no]` codegen flag controls whether `rustc` allows the system linker driver (such as `cc`, `gcc`, `clang`, or `ld`) to link its own default system libraries (for example `libc`, `libgcc_s`, `libm`, or compiler-rt helpers) automatically.

- **Default (`no`)**: On most Unix-like targets, `rustc` passes `-nodefaultlibs` (or target-equivalent flags) to the linker driver and explicitly emits every required native library dependency recorded in crate metadata (e.g., `-lc`, `-lm`, `-lpthread`, `-ldl`, `-lgcc_s`). This keeps link graphs deterministic and prevents unexpected transitive dependencies.
- **Enabled (`yes`)**: `rustc` omits `-nodefaultlibs`, letting the system C compiler driver append its standard default libraries in its own preferred order.

## 2. When Enabling `-C default-linker-libraries=yes` Is Necessary

1. **Custom C/C++ sysroots and vendor toolchains**: Embedded or platform-specific GCC/Clang toolchains sometimes require runtime support libraries (such as `libatomic`, `libssp`, `libgcc_eh`, or custom startup glue) that `rustc`'s built-in target spec does not enumerate explicitly.
2. **Sanitizer or hardening compiler wrappers**: External `cc` wrappers that inject runtime libraries (e.g., custom stack-protector or coverage runtimes) may fail with undefined symbol errors when `-nodefaultlibs` strips the wrapper's default runtime flags.
3. **Static C++ / mixed-language builds**: Linking Rust staticlibs alongside C/C++ objects via a specialized system driver where the driver manages unwinding and math library ordering.

## 3. Interaction with Other Linker Flags and Reproducibility

- **Nix / hermetic builds**: In hermetic toolchains (such as Nix stdenv or Bazel), keeping the default `no` is strongly preferred because explicit crate-declared link inputs avoid silently pulling host or wrapper-injected shared libraries into `DT_NEEDED`.
- **Interaction with `-C target-feature=+crt-static`**: Static musl targets already bundle `libc` and CRT objects inside the Rust target sysroot; enabling `default-linker-libraries=yes` on a musl target can accidentally link dynamic host libraries or cause duplicate symbol collisions.
- **Diagnostic check**: Pass `-Z print-link-args` (nightly) or `RUSTFLAGS="-C link-arg=-Wl,--trace"` to inspect the exact linker command line and verify whether `-nodefaultlibs` is present and which system libraries are resolved.
