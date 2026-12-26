# Research Supplement: Rust Conditional Compilation `target_vendor` Predicate

- **Batch**: `21513-b643` (`code-producer-seat`)
- **Track / Cells**: Track D (`D850-D852`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - The Rust Reference -- Conditional compilation (`[cfg.target_vendor.def]`): https://doc.rust-lang.org/reference/conditional-compilation.html

## Overview

In Rust's conditional compilation system (`#[cfg(...)]`, `#[cfg_attr(...)]`, `cfg!(...)`), `target_vendor` is a compiler-set key-value configuration option (`[cfg.target_vendor.def]`, tested via `tests/ui/cfg/cfg-target-vendor.rs`) set once per compilation to the vendor segment of the active compilation target triple.

## Semantics and Composition

- **Key-value predicate**: Written as `#[cfg(target_vendor = "<vendor>")]` (for example, `"apple"`, `"pc"`, `"unknown"`, `"fortanix"`, `"sony"`, `"uwp"`).
- **Single-valued compiler option**: Set exactly once by `rustc` based on the target specification rather than taking multiple simultaneous values (unlike `target_feature` or `target_has_atomic`).
- **Boolean composition**: Combines with `all(...)`, `any(...)`, and `not(...)` alongside other target predicates (`target_arch`, `target_os`, `target_family`, `target_env`, `target_abi`, `target_endian`, `target_pointer_width`).

## Practical Engineering Guidance

1. **Prefer OS/family/ABI predicates first**: Use `target_os`, `target_family`, or `target_env` when gating syscall or libc APIs; reserve `target_vendor` for genuinely vendor-specific platform families (such as `target_vendor = "apple"` to group macOS, iOS, tvOS, watchOS, and visionOS Darwin targets cleanly in one predicate).
2. **Avoid assuming `"pc"` on all x86/Windows hosts**: Custom or embedded targets frequently set `target_vendor = "unknown"`, so avoid gating generic x86_64 or Linux behavior on `target_vendor = "pc"`.

## Applicability to `developing-today/code`

When auditing cross-platform `#[cfg(...)]` gates in `developing-today/code`, keep `target_vendor` checks narrowly scoped to true vendor ecosystems (e.g., Apple Darwin frameworks) and verify `check-cfg` compatibility across Tier 1 and Tier 2 targets.
