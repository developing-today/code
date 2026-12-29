# Research Supplement: OpenTelemetry Collector `resourcedetectionprocessor`

- **Track / Cells**: Track G (`G430`-`G432`)
- **Batch**: `21513-b326`
- **Issue References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: [Resource Detection processor README - opentelemetry-collector-contrib](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/processor/resourcedetectionprocessor/README.md)

## 1. Role in Collector Pipelines

The **Resource Detection Processor** (`resourcedetection` / `resource_detection`) detects host, container, Kubernetes, and cloud provider metadata from the Collector's runtime environment and appends or overrides resource attributes on incoming traces, metrics, and logs.

Common detectors include `env`, `system`, `ec2`, `ecs`, `eks`, `lambda`, `gcp`, `gke`, `azure`, `aks`, `azurefunctions`, and `heroku`.

## 2. Core Configuration Controls

- **`detectors`**: Ordered list of detectors to execute (e.g., `[env, system]` or `[env, eks]`).
- **`override`** (boolean): Controls whether detected resource attributes overwrite existing attributes already present on incoming telemetry (`override: true`) or only fill missing keys (`override: false`).
- **`timeout` and `retry` Guardrails**:
  - `retry.enabled` (set to `false` to perform a single attempt per detector with no retries), `retry.initial_interval` (default `1s`), `retry.randomization_factor` (default `0.5`), and `retry.max_elapsed_time`.
  - When `retry.max_elapsed_time` is `0`, the whole detection session is bounded by `timeout` (the HTTP client timeout). When positive, `timeout` bounds each individual attempt and `max_elapsed_time` bounds total duration.
  - **Validation Rule**: The processor **rejects** configurations with `retry.enabled: true`, `timeout: 0`, and `retry.max_elapsed_time: 0` -- at least one bound must be positive so a hung metadata endpoint cannot block Collector startup indefinitely.
- **Per-Detector `resource_attributes`**: Individual cloud detectors (such as `ecs`, `eks`, `aks`) allow toggling specific attributes (for example `k8s.cluster.name: { enabled: true }` on AKS/EKS, which is disabled by default) and specifying options such as `node_from_env_var: K8S_NODE_NAME`.

Example configuration:

```yaml
processors:
  resourcedetection:
    detectors: [env, system]
    timeout: 2s
    override: false
```

## 3. Operational Takeaways

1. **Avoid Blocking Startup**: Always keep a finite `timeout` (e.g., `2s`--`15s` depending on cloud IMDS/API latency) so unreachable metadata services fail cleanly rather than stalling Collector boot.
2. **Permissions for Non-Root Containers**: Official Collector images run as a non-root user; detectors querying local sockets (such as Docker) or cloud APIs (such as `EC2:DescribeInstances` for EKS cluster names) require explicit group or IAM permissions.
3. **Preserve Application Attributes**: Prefer `override: false` in gateway Collectors so host-level attributes from the gateway do not clobber workload attributes emitted by remote SDKs.
