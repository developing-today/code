# Research Supplement: OpenTelemetry Collector `resourcedetectionprocessor`

- **Batch**: `21513-b150` (`offset-producer-seat`)
- **Track / Cells**: Track G (`G196`-`G198`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the OpenTelemetry Collector Contrib [`resourcedetectionprocessor`](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/processor/resourcedetectionprocessor/README.md) ([`config.go`](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/processor/resourcedetectionprocessor/config.go)), covering detector ordering, `override` attribute precedence, HTTP metadata timeouts, and DaemonSet vs. Gateway deployment boundaries.

## 2. Configuration Semantics and `override` Precedence (`G196`)

`resourcedetectionprocessor` inspects the host/runtime environment where the Collector runs and merges detected resource attributes (e.g., `host.name`, `cloud.provider`, `cloud.region`, `cloud.availability_zone`, `k8s.node.name`) into incoming telemetry:

- **`detectors`**: Ordered list of detectors (such as `env`, `system`, `ec2`, `gcp`, `azure`, `aks`, `eks`, `k8snode`, `openshift`). Detectors execute in order; earlier detectors take precedence over later ones when they emit the same attribute key.
- **`override` (default `true`)**: Controls whether detected attributes overwrite resource attributes already present on incoming telemetry:
  - `override: true` (default) replaces existing attributes with the Collector host's detected values.
  - `override: false` preserves attributes already set by the instrumented application or upstream agent and only fills in missing keys.
- **`timeout` (default `5s`)**: Bounds HTTP metadata calls (e.g., cloud IMDS endpoints or Kubernetes API lookups) during detection so unreachable metadata services do not stall Collector startup indefinitely.

## 3. Agent/DaemonSet vs. Central Gateway Hazards (`G197`)

- **Local agent / DaemonSet**: Running `resourcedetection` with `system`, `ec2`/`gcp`/`azure`, or `k8snode` is accurate because the Collector shares the node/VM with the emitting workloads. Even on a DaemonSet, setting `override: false` is recommended whenever SDKs already set authoritative `service.*` or `host.*` attributes.
- **Central Gateway Collector**: Running host-level detectors (`system`, `k8snode`, `ec2`) with `override: true` on a centralized Gateway Collector **corrupts** telemetry attribution by overwriting every upstream workload's `host.name`, `k8s.node.name`, or `cloud.availability_zone` with the Gateway pod's own host/node metadata.
- **API call side effects**: As tracked in [`opentelemetry-collector-contrib#31941`](https://github.com/open-telemetry/opentelemetry-collector-contrib/issues/31941), detectors like `k8snode` can still query the Kubernetes API unless configured carefully (`auth_type`, RBAC scoping, and explicit attribute enablement).

## 4. Pipeline Placement (`G198`)

Place `resourcedetection` **after** `memory_limiter` (so load shedding runs first) and **before** `batch` and routing/transform processors that depend on `cloud.*`, `host.*`, or `k8s.node.*` attributes.

## 5. Actionable Engineering & Lint Takeaways

1. **Require explicit `override: false` on shared/gateway Collector pipelines**: Flag `resourcedetection` configs that omit `override` (defaulting to `true`) on multi-tenant or gateway Collectors.
2. **Forbid host-specific detectors (`system`, `k8snode`, `ec2`/`gcp`) on Gateway Collectors**: Restrict host/node detectors to sidecar or DaemonSet agents.
3. **Set explicit `timeout` (e.g., `2s`-`5s`)**: Prevent startup delays when cloud IMDS is blocked by NetworkPolicy or IMDSv2 hop limits.

## 6. References

- [OpenTelemetry Collector Contrib: resourcedetectionprocessor README](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/processor/resourcedetectionprocessor/README.md)
- [OpenTelemetry Collector Contrib: resourcedetectionprocessor config.go](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/processor/resourcedetectionprocessor/config.go)
- [OpenTelemetry Collector Contrib Issue #31941: k8snode detector API query behavior](https://github.com/open-telemetry/opentelemetry-collector-contrib/issues/31941)
