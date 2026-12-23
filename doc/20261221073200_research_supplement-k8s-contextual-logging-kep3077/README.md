# Research Supplement: Kubernetes KEP-3077 -- Contextual Logging

- **Track / Slice**: Track F (`F637-F639`)
- **Batch**: `21513-b481` (`offset-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: Kubernetes SIG Instrumentation, _KEP-3077: Contextual Logging_, `https://github.com/kubernetes/enhancements/blob/master/keps/sig-instrumentation/3077-contextual-logging/README.md` (tracking issue: `https://github.com/kubernetes/enhancements/issues/3077`)

## 1. Core Design: Replacing the Global Logger

Built on top of structured logging (KEP-1602), KEP-3077 replaces process-wide global `klog` calls by passing a `logr.Logger` instance into functions via `context.Context` (retrieved with `klog.FromContext(ctx)`) or an explicit parameter. This gives callers direct control over logging inside callees:

- **Contextual Key/Value Enrichment**: Callers attach key/value pairs that automatically appear on every log entry emitted downstream.
- **Component & Operation Naming**: Callers attach hierarchical names identifying which controller, component, or request triggered a log line.
- **Scoped Verbosity Control**: Callers can dial down verbosity for noisy callees without altering global process flags.
- **Decoupling & Test Isolation**: Third-party consumers of `client-go` can plug in any `logr.Logger` implementation without adopting `klog`, and unit tests can bind a dedicated logger per test case so parallel log output stays attributed to the right test.

## 2. Activation, Transition, and Performance Considerations

- **Opt-In Activation (`ContextualLogger(true)`)**: Traditional `klog.SetLogger` retains its legacy semantics (supporting loggers that rely on `klog` for verbosity checks). Enabling contextual logging uses a dedicated call with `ContextualLogger(true)` so `FromContext` emits directly through the `logr.Logger` without routing through global `klog` state. (Promoted to Beta and enabled by default in Kubernetes 1.30.)
- **Lookup Overhead**: Extracting a logger from `context.Context` on every log line costs more than reading a global singleton; functions that log repeatedly in a loop or hot path should call `klog.FromContext(ctx)` once and reuse the local logger variable.
- **Usage Pitfalls**: Common bugs flagged by the KEP include inconsistent loggers between a `context.Context` and an explicit `logr.Logger` argument, forgetting to propagate a newly derived `ctx`, redundant duplicate key/value pairs, mutating a shared logger variable inside a loop, and discarding return values from `WithValues`/`WithName`.

## 3. Static Analysis (`logcheck`) Enforcement

KEP-3077 pairs runtime adoption with `logcheck` (`golangci-lint` integration) to enforce migration invariants:

- Flag legacy global `klog` calls inside packages converted to contextual logging.
- Validate structured key/value arguments (string keys, paired values, no duplicate keys) across both `klog` and `logr.Logger` calls.
- Detect direct calls to `WithValue`, `WithName`, and `NewContext` where `klog` wrapper functions are required.
- Reject function signatures that redundantly accept both `context.Context` and `logr.Logger`.

## 4. Specification-Generation Relevance

1. **Context-Scoped Dependency Injection**: Passing structured loggers through `context.Context` eliminates hidden global state and enables deterministic per-test observability assertions.
2. **Lint-Enforced Migration**: Pairing an API transition with static linter rules (`logcheck`) prevents regressions back to global logging during multi-release migrations.
