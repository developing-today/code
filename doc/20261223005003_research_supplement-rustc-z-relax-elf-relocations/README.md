# Research Supplement: `rustc -Z relax-elf-relocations`

- **Batch**: `21513-b560` (Track I, items `I742-I744`)
- **Primary References**:
  - [The Rust Unstable Book: relax_elf_relocations](https://doc.rust-lang.org/unstable-book/compiler-flags/relax-elf-relocations.html)
  - [LLVM D64304: X86 -fno-plt GOT __tls_get_addr GOTPCRELX relaxation](https://reviews.llvm.org/D64304)
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Flag Status and Intended Audience

In The Rust Unstable Book (`compiler-flags/relax-elf-relocations.html`), `-Z relax-elf-relocations` is documented as having no tracking issue and is explicitly noted as likely internal to the compiler and not intended for general use. Like other compiler-internal `-Z` codegen flags, it requires a nightly `rustc` toolchain and forwards directly to LLVM's ELF relocation emission controls.

## 2. Underlying ELF Relocation Relaxation Mechanism

On ELF targets (notably x86_64), LLVM can emit relaxable GOT relocation types such as `R_X86_64_GOTPCRELX` and `R_X86_64_REX_GOTPCRELX` instead of legacy `R_X86_64_GOTPCREL`. When relaxable relocations are enabled (`relax-elf-relocations=true`), modern ELF linkers (such as `lld` or GNU `ld` from binutils 2.26+) can rewrite indirect GOT-relative loads or `call *foo@GOTPCREL(%rip)` sequences into direct PC-relative instructions (for example `lea` or direct `call`) when the target symbol resolves locally in the final binary. As illustrated in LLVM `D64304`, this setting also interacts with `-fno-plt` and TLS `__tls_get_addr` codegen paths on x86_64.

## 3. Compatibility Trade-Offs

Disabling relaxable ELF relocations (`-Z relax-elf-relocations=no` / `false`) exists primarily as a toolchain-compatibility escape hatch:

1. **Older Linkers or Assemblers**: Legacy binutils versions or custom ELF loaders that do not recognize `GOTPCRELX` / `REX_GOTPCRELX` relocation types fail at link time unless relaxable relocations are suppressed.
2. **Code Size and Performance**: Keeping relaxable relocations enabled allows the linker to eliminate unnecessary GOT indirections, reducing runtime memory loads and cache pressure in position-independent executables (PIE) and shared libraries.

## 4. Relevance to developing-today/code

For cross-compilation toolchains, Nix build derivations, and low-level ELF target specs in `developing-today/code`:

1. Treat `-Z relax-elf-relocations` as an internal compiler/target-spec diagnostic knob rather than a stable user-facing build flag.
2. When targeting legacy ELF linkers or custom bare-metal/OS loaders, prefer verifying linker support for `GOTPCRELX` relocations or configuring target specifications cleanly rather than relying on ad-hoc nightly `-Z` flags.
