# OpenTelemetry Collector Resource Detection Processor (`resourcedetectionprocessor`): Detectors, Override Precedence, and Bounded Startup Retry

- **Track / Matrix Cells**: Track G (`G346`-`G348`)
- **Epic / Story Refs**: `developing-today/code#20785`, `#18437`, `#21513`
- **Batch**: `21513-b263` (`offset-producer-seat`)
- **Primary Sources**:
  - OpenTelemetry Collector Contrib `resourcedetectionprocessor` README: https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/processor/resourcedetectionprocessor/README.md
  - Splunk Distribution of OpenTelemetry Collector Resource Detection Processor Reference: https://help.splunk.com/en/splunk-observability-cloud/manage-data/splunk-distribution-of-the-opentelemetry-collector/get-started-with-the-splunk-distribution-of-the-opentelemetry-collector/collector-components/processors/resource-detection-processor

## 1. Architectural Role and Lifecycle

The OpenTelemetry Collector Contrib `resourcedetectionprocessor` detects host, container, orchestrator, and cloud provider metadata from the Collector's runtime environment and merges those attributes into the `Resource` section of incoming traces, metrics, and logs. Unlike per-telemetry processors that inspect every batch dynamically (such as `k8sattributesprocessor` matching pod IPs), `resourcedetectionprocessor` resolves its host/environment attributes once during Collector startup and applies the cached resource map to all signals flowing through the pipeline.

This startup-time caching model makes `resourcedetectionprocessor` low-overhead at steady state, but it shifts operational risk to Collector boot: if an Instance Metadata Service (IMDS) or local daemon is momentarily unreachable during node boot, naive startup detection either drops infrastructure attributes permanently or blocks Collector startup.

## 2. Detector Ordering and `override` Precedence

Detectors are declared as an ordered list under `detectors: [...]` (for example, `[env, system, ec2]` or `[env, gcp]`). Two distinct precedence rules govern attribute merging:

1. **Inter-detector precedence**: Detectors execute and merge according to their list order. Placing `env` (which reads `OTEL_RESOURCE_ATTRIBUTES` in `<key1>=<value1>,<key2>=<value2>` format) alongside a cloud detector lets operators inject static overrides or fallbacks alongside auto-discovered cloud metadata.
2. **Incoming-telemetry precedence (`override`)**:
   - `override: true` (default): Detected attributes overwrite existing resource attributes of the same key on incoming telemetry. This is appropriate for agent-mode Collectors running as a DaemonSet or host binary where the host's canonical `host.name` or `cloud.region` should normalize misconfigured client SDKs.
   - `override: false`: Existing resource attributes on incoming telemetry are preserved; detected attributes only backfill missing keys. This is mandatory for gateway-mode Collectors or multi-tenant pipelines where overwriting incoming `host.name` or `cloud.availability_zone` with the gateway's own metadata would corrupt attribution.

## 3. Bounded Startup Detection: `timeout` vs. `retry.max_elapsed_time`

In cloud environments (GCP metadata server, AWS IMDSv2, Azure IMDS, ECS Task Metadata Endpoint V3/V4), metadata endpoints can lag container startup. Modern `resourcedetectionprocessor` configurations separate per-attempt timeouts from total retry budgets:

- **`timeout` only (`retry.max_elapsed_time: 0`)**: When `retry.max_elapsed_time` is `0`, `timeout` bounds the entire detection session.
- **Per-attempt `timeout` with `retry.max_elapsed_time > 0`**: `timeout` bounds each individual detector attempt, while `retry.max_elapsed_time` bounds the total wall-clock wait across exponential backoff retries (`initial_interval`, `max_interval`).
- **Configuration validation guard**: The processor explicitly rejects configurations where `retry.enabled: true`, `timeout: 0`, and `retry.max_elapsed_time: 0` simultaneously, guaranteeing that a hung metadata endpoint cannot stall Collector startup indefinitely.

```yaml
processors:
  resourcedetection/wait_for_metadata:
    detectors: [env, gcp]
    timeout: 5s
    override: false
    retry:
      enabled: true
      initial_interval: 1s
      max_interval: 10s
      max_elapsed_time: 2m
```

## 4. Cloud and Platform Detector Specifics

| Detector        | Metadata Source / Mechanism                                      | Notable Configuration Controls                                                                                   |
| --------------- | ---------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------- |
| `env`           | `OTEL_RESOURCE_ATTRIBUTES` environment variable                  | Key-value CSV parsing; ideal for static tags                                                                     |
| `system`        | Local OS / host inspection (`host.name`, `os.type`, `host.arch`) | Per-attribute `enabled` toggles under `system.resource_attributes`                                               |
| `ec2`           | AWS Instance Metadata Service (IMDS)                             | `max_attempts`, `max_backoff`, `tags` regex allowlist (`^tag1$`), `resource_attributes` toggles                  |
| `ecs`           | AWS ECS Task Metadata Endpoint (TMDE V3 and V4 only)             | Populates ECS cluster, task ARN, container attributes                                                            |
| `eks`           | AWS EKS / IMDS or EKS Pod Identity (for EKS Auto Mode)           | `eks.resource_attributes.k8s.cluster.name.enabled` (off by default); `node_from_env_var` (e.g., `K8S_NODE_NAME`) |
| `azure` / `aks` | Azure IMDS                                                       | `aks.resource_attributes.k8s.cluster.name.enabled` (off by default)                                              |
| `lambda`        | AWS Lambda runtime environment                                   | Short `timeout` (e.g., `0.2s`); `faasMaxMemoryBytes` feature gate reports memory as integer bytes                |
| `openshift`     | OpenShift API endpoint                                           | `address`, `tls.insecure`, `tls.ca_file` (defaults to mounted serviceaccount CA)                                 |

## 5. Failure Modes and Pipeline Design Guidelines

1. **Gateway Attribution Corruption**: Deploying `resourcedetectionprocessor` with `override: true` on a centralized gateway stamps the gateway's `host.name` and `cloud.availability_zone` onto telemetry emitted by remote hosts. Always restrict `resourcedetectionprocessor` to host/node agents, or set `override: false` on gateways.
2. **Startup Blocking vs. Missing Metadata**: Setting `timeout` too aggressively (e.g., `100ms` on cold EC2/GCP VMs) causes silent fallback to empty resource attributes for the lifetime of the Collector process. Use `retry.enabled: true` with a bounded `max_elapsed_time` (such as `30s`-`2m`) and per-attempt `timeout: 5s`.
3. **Unbounded EC2 Tag Cardinality**: Enabling broad regex patterns in `ec2.tags` can inject high-cardinality or rapidly changing cloud tags into metric resource labels, inflating time-series counts downstream. Anchor tag regexes explicitly (`^env$`, `^team$`).
4. **Pipeline Ordering**: Place `resourcedetection` before `batch` and before downstream attribute processors (such as `resource` or `transform`) that derive attributes like `service.instance.id` from `host.name`, so derived rules see the populated host metadata.
   | Detector | Metadata Source / Mechanism | Notable Configuration Controls |
   | --- | --- | --- |
   | `env` | `OTEL_RESOURCE_ATTRIBUTES` environment variable | Key-value CSV parsing; ideal for static tags |
   | `system` | Local OS / host inspection (`host.name`, `os.type`, `host.arch`) | Per-attribute `enabled` toggles under `system.resource_attributes` |
   | `ec2` | AWS Instance Metadata Service (IMDS) | `max_attempts`, `max_backoff`, `tags` regex allowlist (`^tag1$`), `resource_attributes` toggles |
   | `ecs` | AWS ECS Task Metadata Endpoint (TMDE V3 and V4 only) | Populates ECS cluster, task ARN, container attributes |
   | `eks` | AWS EKS / IMDS or EKS Pod Identity (for EKS Auto Mode) | `eks.resource_attributes.k8s.cluster.name.enabled` (off by default); `node_from_env_var` (e.g., `K8S_NODE_NAME`) |
   | `azure` / `aks` | Azure IMDS | `aks.resource_attributes.k8s.cluster.name.enabled` (off by default) |
   | `lambda` | AWS Lambda runtime environment | Short `timeout` (e.g., `0.2s`); `faasMaxMemoryBytes` feature gate reports memory as integer bytes |
   | `openshift` | OpenShift API endpoint | `address`, `tls.insecure`, `tls.ca_file` (defaults to mounted serviceaccount CA) |
