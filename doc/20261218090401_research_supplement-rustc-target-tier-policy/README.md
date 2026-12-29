# The rustc Book -- Target Tier Policy

- **Track / Cells**: Track I (`I448`, `I449`, `I450`)
- **Primary Source**: The rustc Book, _Target Tier Policy_: https://doc.rust-lang.org/rustc/target-tier-policy.html

## Three-Tier Support Model

Rust classifies compilation targets into three formal support tiers based on continuous integration (CI) guarantees, automated test coverage, release artifact availability, and maintainer commitments:

1. **Tier 3 ("Exists in the codebase; no CI guarantees")**:
   - Official Rust CI does **not** build or test Tier 3 targets; official release artifacts are not distributed.
   - Must be able to emit assembly using at least one upstream `rustc` backend from any host target (out-of-tree forks are insufficient).
   - Target names should avoid periods (`.`, which cause issues in Cargo) and avoid confusing or ambiguous labels.
   - Must not impose onerous legal or licensing terms (no NDAs, non-competes, CLAs, or non-commercial restrictions).
   - Targets that stop meeting requirements, go unmaintained, or stop building for extended periods may be removed via PR.
2. **Tier 2 ("Guaranteed to build")**:
   - Rust CI verifies that Tier 2 targets always **build** (`core` / `std` as applicable), and official prebuilt standard library artifacts are shipped, but tests are not guaranteed to run or pass in CI.
   - **Tier 2 with host tools** additionally builds and ships the compiler (`rustc`), Cargo, and host tooling for that platform.
   - Automated notifications to PR authors about Tier 2 test failures are disallowed unless the author explicitly opts in.
3. **Tier 1 ("Guaranteed to work")**:
   - Rust CI verifies that Tier 1 targets both **build and pass the full test suite** on every merge; regressions block landing.
   - Requires a dedicated team of **at least 2 active maintainers**, sustainable CI infrastructure, and clear baseline OS version expectations.

## Lifecycle: Adding, Promoting, and Demoting Targets

- **New targets** enter at Tier 3 via a PR to `rust-lang/rust` completing the Tier 3 checklist and adding platform documentation under `src/doc/rustc/src/platform-support`.
- **Promotion / demotion** follows the compiler team's Forge procedures: targets advance when CI capacity, maintainer coverage, and test reliability meet the next tier's bar, and demote (or split legacy OS baselines into a lower-tier target) when upstream OS versions reach end-of-life or CI/maintainer support lapses.
- **Primary Source**: The rustc Book, _Target Tier Policy_: https://doc.rust-lang.org/rustc/target-tier-policy.html
