# Guidelines -- Pin matching rustc/clang/lld LLVM versions for cross-language LTO (#27236)

Companion to the research supplement in this directory
(`README.md`, batch 21513-b295 Track I). Applies to any crate or
binary in this repo that opts into `-C linker-plugin-lto` for
cross-language (Rust + C/C++/Fortran) link-time optimization.

## Why the pin is mandatory

Linker-plugin LTO does not exchange object files; it exchanges LLVM
bitcode. `rustc` emits bitcode produced by the LLVM version embedded
in that `rustc`, and `clang`/`lld` (or the LLVMgold plugin) must be
able to read it. Bitcode compatibility is only guaranteed within a
matching LLVM major version, and in practice the safe rule is:
**the LLVM major version reported by `rustc -vV` must equal the LLVM
major version of the `clang` and `lld` used in the same build.**
Mismatches fail late (at final link, after full codegen), sometimes
as inscrutable bitcode-reader errors, and can silently disable
optimization instead of erroring. Cargo profile `lto` alone does not
have this problem; it never leaves the Rust toolchain.

## Scope and divergence

Code search on 2026-12-24 found no `-C linker-plugin-lto` usage in
build configuration in `developing-today/code`; mentions are
confined to research supplements and the research catalog. Nothing
needs retrofitting. These guidelines bind the first PR that enables
linker-plugin LTO on any target, and that PR must include the
version check below -- enabling the flag without the check is a
review blocker.

## The pin

1. Read the embedded LLVM version from the pinned toolchain:
   `rustc -vV` prints an `LLVM version:` line. That major version is
   the pin.
2. The Nix toolchain / devshell / CI image for the target must
   provide `clang` and `lld` from the same LLVM major release
   (for example `llvmPackages_19.clang` + `llvmPackages_19.lld`
   when `rustc -vV` reports LLVM 19). Do not rely on whatever
   `clang` happens to be on the host PATH.
3. Pin in one place. The LLVM major version is declared once in the
   toolchain definition, with a comment naming the `rustc` version
   it matches. Bumping the Rust toolchain without re-checking the
   LLVM major is the classic way this breaks; the check below
   exists to catch exactly that.
4. Non-LLD linkers (GNU `ld`, `gold`) need the plugin passed
   explicitly: `-Clinker-plugin-lto=/path/to/LLVMgold.so`, and that
   `.so` must come from the same LLVM major release too. Prefer
   `lld` (`-Clinker=clang -Clink-arg=-fuse-ld=lld`) unless there is
   a recorded reason not to.

## Required CI check

Any target enabling linker-plugin LTO must run a version-alignment
check before the expensive build, failing fast with both versions
named:

```sh
rustc_llvm=$(rustc -vV | sed -n 's/^LLVM version: \([0-9]*\).*/\1/p')
clang_llvm=$(clang --version | sed -n 's/.*clang version \([0-9]*\).*/\1/p' | head -1)
lld_llvm=$(ld.lld --version | sed -n 's/.*LLD \([0-9]*\).*/\1/p' | head -1)
if [ "$rustc_llvm" != "$clang_llvm" ] || [ "$rustc_llvm" != "$lld_llvm" ]; then
  echo "LLVM major mismatch: rustc=$rustc_llvm clang=$clang_llvm lld=$lld_llvm" >&2
  exit 1
fi
```

Adapt the parsing to the pinned tools' actual `--version` output and
unit-test the check with a deliberately mismatched pair; a check
that has never been seen to fail is decoration.

## Platform caveats

- **Windows MSVC**: linker-plugin LTO is unsupported together with
  `-C prefer-dynamic` (which proc-macro loading relies on). On
  `x86_64-pc-windows-msvc` with `clang-cl`/`lld-link`, set
  `-Clinker=lld-link` in `RUSTFLAGS` so nested Cargo invocations
  (build scripts, proc-macros) do not inherit a broken linker
  configuration. If a Windows target cannot satisfy this, it does
  not get linker-plugin LTO; record the exclusion beside the flag.
- **Thin vs fat**: `-flto=thin` on the C/C++ side pairs with
  linker-plugin LTO for incremental-friendly builds; fat LTO
  maximizes cross-language inlining at much higher link cost.
  State which one a target uses and why; do not drift between them
  across CI and release builds.
- **Enablement is via `RUSTFLAGS`**, not `Cargo.toml`: Cargo
  profiles expose Rust-only `lto` but not cross-language
  linker-plugin LTO. Keep the flag in the target's build definition
  (Nix derivation / CI job), never in a developer's shell profile,
  so local and CI builds agree.
- **Measure before globalizing**: enabling linker-plugin LTO for a
  release profile requires recorded binary-size and hot-path
  measurements against the non-LTO build, plus link-time cost.
  "It should be faster" is not evidence.

## Review checklist for the enabling PR

- [ ] `rustc -vV` LLVM major == clang major == lld major, pinned in
      the toolchain definition with the matching rustc named.
- [ ] CI version-alignment check present and demonstrated to fail
      on a mismatched pair.
- [ ] Thin/fat choice stated; Windows exclusion recorded if
      applicable.
- [ ] Size/performance/link-time measurements recorded on the PR.

Refs #27236, #21513, #18437, #20785.
