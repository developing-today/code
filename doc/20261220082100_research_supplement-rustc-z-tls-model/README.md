# Research Supplement: `rustc` `-Z tls-model` Compiler Flag

- **Batch**: `21513-b434` (`code-producer-seat`)
- **Track / Cells**: Track I (`I574-I576`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: https://doc.rust-lang.org/beta/unstable-book/compiler-flags/tls-model.html

## 1. Purpose and Scope

`-Z tls-model=<model>` is an unstable nightly `rustc` compiler flag that overrides the Thread-Local Storage (TLS) access model emitted by codegen (LLVM) for thread-local variables. Available values can be inspected via `rustc --print tls-models`.

## 2. Supported TLS Models

Per The Rust Unstable Book and `rustc --print tls-models`, the flag accepts five models:

| Model            | Semantics and Typical Use                                                                                                                                                                               |
| ---------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `global-dynamic` | General Dynamic (GD) TLS model; works across dynamically loaded shared libraries (`dlopen`) at the cost of a runtime TLS lookup call.                                                                   |
| `local-dynamic`  | Local Dynamic (LD) TLS model; usable when TLS symbols are accessed only within the defining dynamic shared object, amortizing lookup overhead across multiple local TLS variables.                      |
| `initial-exec`   | Initial Exec (IE) TLS model; uses static GOT-relative offsets for libraries loaded at program startup (faster than GD/LD, but unsuitable for arbitrary `dlopen` modules unless static TLS slots exist). |
| `local-exec`     | Local Exec (LE) TLS model; fastest direct thread-pointer offset access, valid only inside the main executable (not shared libraries).                                                                   |
| `emulated`       | Emulated TLS (e.g., `__emutls_get_address`); software-managed TLS fallback for targets lacking native ELF/OS TLS support.                                                                               |

## 3. Operational and Engineering Notes

- **Shared Libraries and NIFs**: Selecting `local-exec` or `initial-exec` when compiling a `cdylib` or runtime-loaded plugin (such as an Erlang/Elixir NIF or Python extension) can fail at link time or fail at runtime during `dlopen` with static-TLS exhaustion errors. Conversely, `global-dynamic` is the safest choice for `dlopen`-loaded libraries.
- **Performance vs. Flexibility**: Static executables typically default to `local-exec` or `initial-exec` for minimal overhead on `thread_local!` access; overriding `-Z tls-model` is mainly useful when cross-compiling, debugging dynamic-loader TLS limits, or matching a host C/C++ toolchain's TLS ABI.

## 4. Verification and Handoff Notes

- Additive docs-only supplement (`compiled_by_producer: false`).
- Integrator verification: confirm Unstable Book URL resolves and verify model names against `rustc --print tls-models`.
