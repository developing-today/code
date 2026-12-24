# Research Supplement: Kubernetes KEP-6080 DRA Derived Attributes

- **Batch**: `21513-b609` (`Track F`, cells `F805-F807`)
- **Tracking**: Refs #21513, Refs #18437, Refs #20785
- **Primary Sources**:
  - Kubernetes KEP-6080: DRA Derived Attributes -- https://www.kubernetes.dev/resources/keps/6080/
  - Kubernetes Enhancements Issue #6080 -- https://github.com/kubernetes/enhancements/issues/6080

## 1. Problem Statement and Motivation

Kubernetes Dynamic Resource Allocation (DRA) supports co-allocating devices via `.devices.constraints[].matchAttribute` and `distinctAttribute`. Literal matching against vendor-published static attributes breaks down when workloads must group heterogeneous hardware (such as a GPU, a NIC, and a CPU) across differing vendor schemas or extract a shared PCI/NUMA identifier from a formatted topology string.

KEP-6080 (alpha in Kubernetes v1.37 behind the `DRADerivedAttributes` feature gate) introduces `derivedAttributes` on `.devices.requests[]`. Users define scoped, per-device CEL expressions that synthesize virtual grouping keys on the fly, avoiding cross-vendor attribute standardization bottlenecks without forcing combinatorial cross-device CEL evaluation during scheduling.

## 2. Scheduler Evaluation Model and Precedence

In `pkg/scheduler/framework/plugins/dynamicresources`:

1. **AST Compilation and Caching**: The dynamicresources plugin compiles the CEL expressions declared in `derivedAttributes` for all requests in a Pod's `ResourceClaims` and caches the compiled ASTs.
2. **Per-Device Scoped Evaluation**: When evaluating candidate devices for a request, the plugin runs the cached CEL expressions against each individual `Device` object and stores computed values in a temporary map associated with that candidate device. Scoping evaluation to a single device preserves the scheduler constraint engine's early-pruning efficiency.
3. **Constraint Lookup Precedence**: When evaluating `matchAttribute` and `distinctAttribute`, the plugin checks whether the attribute name matches a cached derived attribute on the candidate device's request first, and falls back to the static attribute on the `Device` object if absent. Mismatched values across requests prune the permutation immediately.
4. **List and Scalar Semantics**: When a derived attribute returns a list, `matchAttribute` applies the non-empty intersection semantics defined by KEP-5491; scalar return values are treated as single-element lists.

## 3. Operational Boundaries and Downgrade Behavior

- **Feature Gate Lifecycle**: Disabling `DRADerivedAttributes` blocks creating or updating `ResourceClaim` objects that specify `derivedAttributes`. Existing claims referencing derived attributes fail validation on update, and the scheduler ignores derived attributes during filtering.
- **Performance Trade-Offs**: Evaluating derived attributes prior to selectors incurs early evaluation overhead across all candidate devices; benchmark coverage lives under `test/integration/scheduler_perf/dra/derived-attributes`.
- **Naming Hygiene**: Strictly bare derived attribute names (for example `shared-numa`) establish a syntactic boundary against FQDN static attributes, preventing accidental shadowing of vendor-published keys.
