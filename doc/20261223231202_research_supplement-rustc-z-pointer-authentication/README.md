# Research Supplement: Rust Unstable Book -- `-Z pointer-authentication`

- **Track / Cells**: Track I (`I799-I801`)
- **Batch**: `21513-b605` (`code-producer-seat`)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - The Rust Unstable Book, _`pointer_authentication`_: https://doc.rust-lang.org/beta/unstable-book/compiler-flags/pointer-authentication.html
  - The Rust Unstable Book, _`branch_protection`_ (related ARM64 PAC/BTI return-address signing): https://doc.rust-lang.org/beta/unstable-book/compiler-flags/branch-protection.html

## 1. Purpose and Syntax

The unstable `-Z pointer-authentication` compiler flag controls fine-grained hardware pointer authentication code (PAC) hardening options in `rustc` (primarily targeting AArch64 / ARM64 environments with ARMv8.3-A+ pointer authentication support).

The flag accepts a comma-separated list of pointer authentication options, where each option is prefixed with `+` to enable or `-` to disable it:

```text
-Z pointer-authentication=+option1,-option2
```

## 2. Documented Options

From the Rust Unstable Book specification for `pointer_authentication`, available options include:

- **`aarch64-jump-table-hardening`**: Enables hardened codegen lowering for jump-table dispatch on AArch64 targets, mitigating control-flow hijacking through corrupted jump-table targets.
- **`auth-traps`**: Emits immediate trap sequences when a pointer authentication check fails, rather than relying solely on canonical-address poisoning / deferred faulting when the unauthenticated pointer is later dereferenced.

## 3. Relationship to `-Z branch-protection` and ABI Compatibility

1. **Complement to `-Z branch-protection`**: While `-Z branch-protection` configures coarse-grained ARM64 return-address signing (`pac-ret`, `leaf`, `b-key`) and Branch Target Identification (`bti`), `-Z pointer-authentication` exposes finer-grained PAC codegen controls such as `auth-traps` and `aarch64-jump-table-hardening`.
2. **ABI and cross-crate consistency**: Enabling pointer authentication features that alter pointer representation or signing conventions requires consistent flags across linked Rust crates and foreign C/C++ objects on targets using pointer authentication ABIs (such as `arm64e`).
3. **Unstable gate**: Because `-Z pointer-authentication` is an unstable nightly compiler flag, production builds must pin toolchain versions and verify target CPU/OS support for PAC instructions and trap behavior before deployment.
