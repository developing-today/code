# `rustc` `-C relocation-model`, `-C code-model`, and `crt-static` Linking Interactions

- **Batch**: `21513-b297` (`Track I`, cells `I391`-`I393`)
- **Primary Sources**:
  - [Codegen Options -- The rustc book](https://doc.rust-lang.org/rustc/codegen-options/index.html)
  - [Codegen Options (relocation-model & linking effects) -- The rustc book (beta)](https://dev-doc.rust-lang.org/beta/rustc/codegen-options/index.html)

## 1. Relocation Models (`-C relocation-model`) (I391)

`-C relocation-model` controls whether `rustc` emits position-independent code (PIC/PIE) or fixed-address code:

- **Primary models**: `pic` (default on most modern targets to support ASLR/PIE and shared libraries), `pie`, and `static` (non-relocatable code for opting out of PIC/PIE).
- **Special models**: `dynamic-no-pic` (Darwin-specific legacy option; the rustc book explicitly advises using `-C relocation-model=static` rather than `dynamic-no-pic` to opt out of PIC/PIE), `ropi` / `rwpi` / `ropi-rwpi` (embedded ARM position-independent read-only/read-write data), and `default` (resets a previously passed CLI flag back to the target's default).

## 2. Code Models (`-C code-model`) & Address-Range Trade-Offs (I392)

`-C code-model` constrains the address ranges symbols may occupy, letting LLVM select more compact addressing instructions:

- Supported values are `tiny`, `small` (default for most targets), `kernel`, `medium`, and `large` (semantics follow architecture ABIs such as the System V x86-64 ABI).
- Choosing `kernel` or `large` is typically reserved for OS kernels, JITs, or binaries exceeding the 2 GiB small-model offset range.

## 3. Interaction with `-C target-feature=+crt-static` (I393)

- **Static-link precedence**: On targets that do not support both position-independent and statically linked executables simultaneously, `-C target-feature=+crt-static` takes precedence over `-C relocation-model=pic`, instructing the linker (`-static`) to emit a statically linked non-PIE executable.
- **Engineering takeaways for `developing-today/code`**:
  - Leave `-C relocation-model` and `-C code-model` at target defaults for standard user-space services to preserve ASLR/PIE hardening.
  - When producing static musl or bare-metal artifacts, explicitly verify whether `+crt-static` disabled PIE and document the resulting relocation model in release build scripts.

Refs #21513
Refs #18437
Refs #20785
