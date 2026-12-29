# Track H Supplement (H49-H51): Feature Flags, OpenFeature & Progressive Delivery

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track H (Developer Experience, Build, CI & Release Engineering) -- `H49`, `H50`, `H51`
- **Created**: 2026-12-12T02:03:00Z

## 1. Scope & Motivation

Shipping incremental changes on `main` without long-lived feature branches requires
decoupling **deployment** (delivering binaries to hosts) from **release** (exposing
behavior to users). Runtime feature flags enable canary rollouts, instant kill-switch
rollbacks, and safe trunk-based development -- provided teams manage flag lifecycles
so stale toggles do not accumulate into untestable dead code.

## 2. Feature Flag Taxonomy & Lifespans (`H49`)

| Flag Category         | Typical Lifespan       | Purpose                                                       | Cleanup Rule                                            |
| --------------------- | ---------------------- | ------------------------------------------------------------- | ------------------------------------------------------- |
| **Release Toggle**    | Days to weeks          | Hide incomplete trunk work; ramp 1% -> 10% -> 100%            | Mandatory removal PR once at 100% and stable            |
| **Experiment Toggle** | Weeks to months        | Controlled A/B comparison with telemetry                      | Remove losing branch immediately after decision         |
| **Ops Toggle**        | Permanent / long-lived | Load shedding, graceful degradation under spikes              | Document owner and test degraded path in CI             |
| **Permission Toggle** | Permanent              | Capability gating (e.g., early-access or enterprise features) | Treat as authorization policy, not ad-hoc boolean       |
| **Kill Switch**       | Permanent              | Emergency shutoff without redeploying                         | Default-safe fallback when flag provider is unreachable |

Primary references:

- OpenFeature official specification & introduction: https://openfeature.dev/docs/reference/intro
- Progressive delivery with feature flags and OpenFeature (Dynatrace): https://www.dynatrace.com/news/blog/progressive-delivery-done-right/
- Feature flags & progressive delivery lifecycle guide: https://startupmethods.com/chapter/feature-flags-progressive-delivery

## 3. Vendor-Agnostic Flagging with OpenFeature (`H50`)

OpenFeature defines a standardized client SDK and provider interface so application
code evaluates flags through a single API while keeping the backing store swappable:

- **Swappable Backends**: Teams can start with a lightweight local JSON/env provider
  for self-hosted ID deployments and later swap in a hosted or flagd provider without
  rewriting call sites (`OpenFeature.setProvider(...)`).
- **Evaluation Context & Observability**: Passing structured evaluation context
  (tenant, environment, ring) enables deterministic ring rollouts (`developer` ->
  `early` -> `stable`), while emitting flag evaluation attributes onto `tracing`
  spans makes regressions attributable to specific flag states.

## 4. Lifecycle Hygiene & Guardrails for ID (`H51`)

1. **Default-Safe Fallbacks**: Every flag evaluation must supply a conservative
   compiled default so a missing config file or unreachable provider never breaks
   startup or exposes incomplete features.
2. **Expiration Metadata**: Tag every temporary release toggle with an owner and
   target removal date/issue so cleanup is tracked alongside the rollout.
3. **Avoid Nested Flag Matrices**: Keep runtime flags coarse-grained at subsystem
   boundaries rather than scattering interdependent booleans across hot loops,
   bounding the number of combinations CI must test.
   | Flag Category | Typical Lifespan | Purpose | Cleanup Rule |
   | --- | --- | --- | --- |
   | **Release Toggle** | Days to weeks | Hide incomplete trunk work; ramp 1% -> 10% -> 100% | Mandatory removal PR once at 100% and stable |
   | **Experiment Toggle** | Weeks to months | Controlled A/B comparison with telemetry | Remove losing branch immediately after decision |
   | **Ops Toggle** | Permanent / long-lived | Load shedding, graceful degradation under spikes | Document owner and test degraded path in CI |
   | **Permission Toggle** | Permanent | Capability gating (e.g., early-access or enterprise features) | Treat as authorization policy, not ad-hoc boolean |
   | **Kill Switch** | Permanent | Emergency shutoff without redeploying | Default-safe fallback when flag provider is unreachable |
