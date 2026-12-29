# Research Supplement: Feature Flags, Cargo Feature Hygiene, and OpenFeature Rollouts (Track G: G40-G42)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track G (G40 OpenFeature vendor-neutral evaluation APIs and deterministic consistent-hashing rollouts, G41 compile-time Cargo features vs. runtime configuration flags and avoiding feature-matrix combinatorics, G42 flag lifecycle hygiene, stale-flag cleanup, and offline-safe kill-switch defaults)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

ID evolves across both self-hosted single binaries and hosted gateways. Mixing up compile-time Cargo feature flags, long-lived operational kill switches, and short-lived release toggles leads to untestable build matrices and dead-code accumulation:

1. How does OpenFeature decouple application evaluation code from flag-storage backends (local TOML/env files, remote control planes, or test mocks)?
2. When should a toggle be a compile-time Cargo feature vs. a runtime flag, and how do Cargo's additive-feature rules and `cargo-hack` prevent broken builds?
3. What lifecycle discipline prevents temporary rollout flags from turning into permanent, untested conditional branches?

## 2. Primary Source Findings

### 2.1 OpenFeature APIs and Deterministic Bucketing (G40)

OpenFeature defines a vendor-neutral specification (with an official Rust SDK) separating flag evaluation call sites (`get_bool_value`, `get_string_value`, structured `EvaluationContext`) from swappable providers (static config files, environment variables, or remote flag services) (see [OpenFeature Specification](https://openfeature.dev/specification/) and [OpenFeature Rust SDK](https://github.com/open-feature/rust-sdk)).

- **Consistent bucketing**: Gradual percentage rollouts hash `(flag_key, targeting_key)` (e.g., workspace ID or node ID) rather than rolling random dice per request, guaranteeing sticky, deterministic behavior across restarts and replicas.
- **Typed defaults at call sites**: Every OpenFeature evaluation call requires an explicit default value returned immediately if a provider is offline, misconfigured, or missing the flag.

### 2.2 Compile-Time Cargo Features vs. Runtime Flags (G41)

Cargo features are strictly **additive** across a workspace dependency graph: if crate A enables `foo/feature_x` and crate B does not, Cargo unifies features and compiles `foo` with `feature_x` enabled for both (see [The Cargo Book: Features](https://doc.rust-lang.org/cargo/reference/features.html)).

- **Use Cargo features only for**: Optional heavy dependencies (e.g., optional storage backends, TLS implementations, or platform-specific crates) and `no_std`/WASM target splits -- never for mutually exclusive modes or runtime business toggles.
- **Testing the feature matrix**: Adding `N` Cargo features creates `2^N` combinations; tools like `cargo-hack --feature-powerset` verify that optional combinations still compile cleanly without silently relying on default features (see [cargo-hack Documentation](https://docs.rs/cargo-hack/latest/cargo_hack/)).

### 2.3 Flag Taxonomy and Lifecycle Hygiene (G42)

Martin Fowler's feature-toggle taxonomy distinguishes four categories with very different lifetimes: **Release toggles** (days/weeks, remove right after launch), **Experiment toggles** (weeks, remove after decision), **Ops / kill-switch toggles** (months/permanent, protect degradation paths), and **Permission / entitlement toggles** (long-lived, tied to capability/plan models) (see [Martin Fowler: Feature Toggles](https://martinfowler.com/articles/feature-toggles.html)).

- **Anti-rot rule**: Every release toggle must carry an owner and target removal date (or linked cleanup issue) at creation time; keep toggle checks at thin routing/factory edges rather than scattering `if flag_enabled` branches deep inside domain logic.

## 3. Design Implications for ID

| Toggle Category           | Implementation Mechanism for ID                                | Guardrail                                                              |
| :------------------------ | :------------------------------------------------------------- | :--------------------------------------------------------------------- |
| Optional crates / targets | Additive Cargo features (`Cargo.toml`)                         | Keep count small; validate key combinations in CI with `cargo-hack`    |
| Short-lived rollout flags | Runtime flag registry (local config / OpenFeature provider)    | Mandatory expiry/removal issue; remove branch once rollout hits 100%   |
| Operational kill switches | Runtime config reloadable without recompile                    | Must fail safe offline using explicit compiled-in default              |
| Capability / access rules | Capability tokens / policy engine (never ad-hoc feature flags) | Keeps security enforcement auditable and independent of rollout config |

## 4. Open Questions and Follow-Up Hooks

- Should ID maintain a single declarative `flags.toml` registry checked into the repo so CI can automatically flag expired release toggles?
- Which current `pkgs/id` Cargo features (if any) are runtime-configurable concerns that should move out of compile-time `#[cfg(feature = ...)]` gates?

## 5. Primary Sources

1. [OpenFeature Specification](https://openfeature.dev/specification/)
2. [OpenFeature Rust SDK](https://github.com/open-feature/rust-sdk)
3. [The Cargo Book: Features](https://doc.rust-lang.org/cargo/reference/features.html)
4. [Martin Fowler: Feature Toggles](https://martinfowler.com/articles/feature-toggles.html)
5. [cargo-hack Crate Documentation](https://docs.rs/cargo-hack/latest/cargo_hack/)
   | Toggle Category | Implementation Mechanism for ID | Guardrail |
   | :--- | :--- | :--- |
   | Optional crates / targets | Additive Cargo features (`Cargo.toml`) | Keep count small; validate key combinations in CI with `cargo-hack` |
   | Short-lived rollout flags | Runtime flag registry (local config / OpenFeature provider) | Mandatory expiry/removal issue; remove branch once rollout hits 100% |
   | Operational kill switches | Runtime config reloadable without recompile | Must fail safe offline using explicit compiled-in default |
