# Research Supplement: `rustc` Unstable Flag `-Z direct-access-external-data`

- **Batch / Cell**: `21513-b418` / Track I (`I553-I555`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - [The Rust Unstable Book: `direct_access_external_data`](https://doc.rust-lang.org/beta/unstable-book/compiler-flags/direct-access-external-data.html)
  - [Rust Compiler Team MCP #707: `-Z direct-access-external-data`](https://github.com/rust-lang/compiler-team/issues/707)
  - [LLVM Review D92633: `-f[no-]direct-access-external-data`](https://reviews.llvm.org/D92633)

## 1. Flag Semantics and Supported Values

`-Z direct-access-external-data` is an unstable `rustc` codegen flag (modeled on Clang's `-f[no-]direct-access-external-data`) that controls whether codegen accesses external data symbols directly (for example, via PC-relative relocations) or indirectly through the Global Offset Table (GOT):

- **`yes`**: Do not use GOT indirection to reference external data symbols. In LLVM IR, an external `static` declaration such as `extern "C" { static VAR: i32; }` is emitted with `dso_local` (`@VAR = external dso_local ... global i32`).
- **`no`**: Use GOT indirection to reference external data symbols. In LLVM IR, the external `static` is emitted without `dso_local` (`@VAR = external ... global i32`).
- **Omitted**: Falls back to each target's default relocation/DSO-locality policy.

## 2. ABI, Relocation, and Linker Trade-Offs

- **Direct Access (`yes`)**: Eliminates the extra GOT load (for example, on x86-64 compiling to a direct PC-relative load instead of loading the address from `@GOTPCREL` and dereferencing). In ELF executables (`-fno-pic`/`-fpie`), direct access to data defined in a shared library can trigger ELF copy relocations (`R_*_COPY`); in shared libraries (`-fpic`), direct access requires the symbol to resolve within the same DSO or via linker flags such as `-Bsymbolic` / `--dynamic-list`, otherwise linking fails.
- **GOT Indirection (`no`)**: Avoids copy relocations and preserves ELF symbol interposition / shared-object compatibility at the cost of a GOT-indirect access (which modern linkers can often relax when the definition ends up local).
- **Platform Differences**: On COFF (Windows), external data behaves like direct access unless `dllimport` is specified; on Mach-O, behavior follows the target's PIC/non-PIC rules.

## 3. Relevance to `developing-today/code`

Understanding `-Z direct-access-external-data` and LLVM `dso_local` codegen semantics is valuable for FFI boundaries, static vs. dynamic linking performance tuning, and avoiding unexpected copy relocations in Rust toolchains used by `developing-today/code`.

## 4. Verification Checklist for Integrator

- Verify all source URLs resolve and match the Rust Unstable Book and MCP #707 descriptions.
- Confirm ASCII cleanliness and markdown formatting (`git diff --check`).
