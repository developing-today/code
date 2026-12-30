# Research Supplement: OpenTelemetry Collector Contrib -- `azuremonitorreceiver`

- **Issue Tracking**: Refs #21513, Refs #18437, Refs #20785
- **Track / Slot**: Track G (`G700-G702`)
- **Primary Component**: `opentelemetry-collector-contrib/receiver/azuremonitorreceiver`
- **Telemetry Signals**: Metrics (Azure Monitor platform metrics across subscriptions, resource groups, and services)
- **Producer Mode**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Scope and Architecture

`azuremonitorreceiver` scrapes Azure platform metrics directly from the Azure Monitor REST API (`Microsoft.Insights/metrics`) using Azure Resource Manager (ARM) discovery. It enumerates matching resources across configured subscriptions, queries metric definitions and time-series values on a configurable scrape cadence, and maps Azure metric dimensions and resource IDs into OpenTelemetry metric data points and resource attributes.

## 2. Configuration Schema

```yaml
receivers:
  azuremonitor:
    subscription_ids:
      - ${env:AZURE_SUBSCRIPTION_ID}
    tenant_id: ${env:AZURE_TENANT_ID}
    client_id: ${env:AZURE_CLIENT_ID}
    client_secret: ${env:AZURE_CLIENT_SECRET}
    authentication: service_principal
    cloud: AzureCloud
    resource_groups:
      - prod-rg
    services:
      - Microsoft.Compute/virtualMachines
      - Microsoft.DBforPostgreSQL/flexibleServers
    collection_interval: 60s
    cache_resources: 86400
    cache_resources_definitions: 86400
    maximum_number_of_metrics_in_a_call: 20
    append_tags_as_attributes:
      - env
      - team
```

### 2.1 Key Configuration Parameters

| Field                                 | Default             | Semantics                                                                                                                                                  |
| :------------------------------------ | :------------------ | :--------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `authentication`                      | `service_principal` | Auth mode: `service_principal` (`tenant_id`/`client_id`/`client_secret`), `workload_identity`, or `default` (`DefaultAzureCredential` / Managed Identity). |
| `subscription_ids`                    | Required            | One or more Azure subscription UUIDs to discover and scrape.                                                                                               |
| `cloud`                               | `AzureCloud`        | Target Azure cloud environment (`AzureCloud`, `AzureUSGovernment`, `AzureChinaCloud`).                                                                     |
| `resource_groups` / `services`        | All                 | Allowlists restricting ARM discovery to specific resource groups and Azure resource provider types.                                                        |
| `cache_resources`                     | `86400` (24h)       | Seconds to cache discovered ARM resource inventories, reducing ARM read-API quota burn.                                                                    |
| `maximum_number_of_metrics_in_a_call` | `20`                | Azure Monitor API hard limit on comma-separated metric names per single `metrics` REST request (max 20).                                                   |
| `append_tags_as_attributes`           | `[]`                | Specific Azure resource tag keys (or `["*"]`) promoted to OpenTelemetry resource attributes.                                                               |

## 3. Metric Naming, Aggregations, and Resource Attributes

- **Metric Names**: Emitted as `azure_<metric_name_snake_case>` (or namespace-prefixed per receiver version) with aggregation suffixes (`average`, `total`, `minimum`, `maximum`, `count`) matching the requested Azure Monitor aggregation types.
- **Resource Attributes**: `azuremonitor.subscription_id`, `azuremonitor.resource_group`, `azuremonitor.resource_id`, `azuremonitor.resource_type`, `azuremonitor.location`, plus selected `azuremonitor.tag.<key>` attributes.

## 4. Operational Constraints and Failure Modes

- **ARM Read Throttling (HTTP 429)**: Azure Resource Manager enforces per-subscription read limits (e.g., 12,000 reads/hour per subscription/region). Misconfiguring `cache_resources` too low or scraping unfiltered subscriptions causes 429 throttling and missing scrape intervals.
- **20-Metric Batch Cap**: Azure Monitor rejects requests listing more than 20 metric names in a single query; `maximum_number_of_metrics_in_a_call` MUST remain `<= 20`.
- **RBAC Least Privilege**: The service principal or managed identity requires only the built-in **Monitoring Reader** role on target subscriptions or resource groups.
- **Secrets Handling**: Inject `client_secret` via environment variables or secret stores; prefer `workload_identity` or Managed Identity in AKS/Azure VMs to eliminate static secrets.

## 5. Implementation & Audit Checklist for Spec-Gen

- Enforce `1 <= maximum_number_of_metrics_in_a_call <= 20` in config validation.
- Require `tenant_id`, `client_id`, and `client_secret` only when `authentication == "service_principal"`.
- Recommend explicit `resource_groups` and `services` filters plus `cache_resources >= 3600` to stay well inside ARM read quotas.
- Validate `cloud` against supported Azure cloud endpoints (`AzureCloud`, `AzureUSGovernment`, `AzureChinaCloud`).
