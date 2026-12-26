# RFC 9808 Living Specification: CDNI Capacity Capability Advertisement Extensions

- **Batch / Track**: `21513-b700` / Track F (`F925-F927`)
- **Primary Source**: [RFC 9808](https://www.rfc-editor.org/info/rfc9808/) -- _Content Delivery Network Interconnection (CDNI) Capacity Capability Advertisement Extensions_ (IETF Standards Track, Proposed Standard, July 2025; A. Ryan, B. Rosenblum, N. Sopher; CDNI WG, WIT Area; DOI `10.17487/RFC9808`)
- **Supplements**: RFC 8008 (CDNI Request Routing: Footprint and Capabilities Semantics), RFC 8006 (CDNI Metadata)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Scope and Operational Model

RFC 9808 defines two additional Footprint and Capabilities Advertisement Interface (FCI) Capability Objects -- `FCI.Telemetry` and `FCI.CapacityLimits` -- allowing a downstream CDN (dCDN) to advertise advisory Not-to-Exceed (NTE) traffic delegation limits and aligned near-real-time telemetry sources to an upstream CDN (uCDN).

1. **Advisory Delegation Feedback**: Advertised capacity limits inform uCDN request routers how much traffic may be delegated; they do not represent a guarantee, commitment, or reservation of capacity.
2. **Paired Limit + Telemetry Semantics**: Each `CapacityLimit` object references a dCDN-provided Telemetry Source (`id` + `metric`) so both uCDN and dCDN compare current usage against the same unambiguous data source.
3. **TTL and Caching**: Limit validity follows the underlying transport TTL (for example, HTTP `Cache-Control`) or an out-of-band agreement. Inline `current` usage values inside `FCI.CapacityLimits` are NOT RECOMMENDED because they reduce response cacheability.
4. **Multi-Hop Aggregation**: When a uCDN delegates traffic to one or more dCDNs, the uCDN must aggregate dCDN telemetry with its own metrics when reporting usage upstream to a Content Provider so delegated traffic remains accounted for.

## 2. Capability Objects and Wire Schema

### 2.1 `FCI.Telemetry` (`sources`)

- **`sources`** (JSON array of Telemetry Source objects, mandatory-to-specify):
  - **`id`** (String, mandatory): Unique across all Telemetry Source objects in the advertisement and consistent across advertisements.
  - **`type`** (String, mandatory): Value from the IANA _CDNI Telemetry Source Types_ registry (initially `generic`).
  - **`metrics`** (JSON array of Telemetry Source Metric objects, mandatory):
    - `name` (String, mandatory): Unique within the containing Telemetry Source and consistent across advertisements.
    - `time-granularity` (Unsigned Integer, optional): Window in seconds (e.g., `300` for 5 minutes).
    - `data-percentile` (Unsigned Integer, optional): Percentile over `time-granularity` (e.g., `50` for median); omission MUST mean the arithmetic mean.
    - `latency` (Unsigned Integer, optional): Seconds the metric lags real-time so the uCDN can model feedback delay.
  - **`configuration`** (JSON object, optional): Source-specific configuration (out-of-band for `generic`; forward-compatible hook for future formal telemetry interfaces).

### 2.2 `FCI.CapacityLimits` (`limits`)

- **`limits`** (JSON array of CapacityLimit objects, mandatory-to-specify). Multiple limits within an advertisement MUST be evaluated with logical **AND** (uCDN respects all applicable limits, not merely the most specific).
  - **`limit-type`** (String, mandatory): Registered value from _CDNI Capacity Limit Types_.
  - **`maximum-hard`** (Unsigned Integer, mandatory): Maximum available capacity unit.
  - **`maximum-soft`** (Unsigned Integer, optional): Threshold where uCDN SHOULD shed/reduce traffic before hitting `maximum-hard`; MUST be strictly less than `maximum-hard` (defaults to `maximum-hard` if omitted).
  - **`id`** (String, optional): Unique relational identifier within the advertisement.
  - **`current`** (Unsigned Integer, optional, NOT RECOMMENDED): Inline usage snapshot for deployments without an external Telemetry Source.
  - **`telemetry-source`** (`CapacityLimitTelemetrySource`, optional): Maps the limit via mandatory `id` (Telemetry Source `id`) and mandatory `metric` (Telemetry Source Metric `name`).

```json
{
  "capabilities": [
    {
      "capability-type": "FCI.CapacityLimits",
      "capability-value": {
        "limits": [
          {
            "id": "capacity_limit_region1",
            "limit-type": "egress",
            "maximum-hard": 50000000000,
            "maximum-soft": 25000000000,
            "telemetry-source": {
              "id": "capacity_metrics_region1",
              "metric": "egress_5m"
            }
          }
        ]
      }
    }
  ]
}
```

## 3. IANA Registries

| Registry                    | Value                | Units / Description                              | Policy / Reference                |
| --------------------------- | -------------------- | ------------------------------------------------ | --------------------------------- |
| CDNI Payload Types          | `FCI.Telemetry`      | Advertises Telemetry Sources and metrics         | RFC 9808                          |
| CDNI Payload Types          | `FCI.CapacityLimits` | Advertises NTE capacity limits tied to telemetry | RFC 9808                          |
| CDNI Telemetry Source Types | `generic`            | Source-agnostic telemetry advertisement          | Specification Required (RFC 8126) |
| CDNI Capacity Limit Types   | `egress`             | Bits per second                                  | Specification Required (RFC 8126) |
| CDNI Capacity Limit Types   | `requests`           | Requests per second                              | Specification Required (RFC 8126) |
| CDNI Capacity Limit Types   | `storage-size`       | Total bytes                                      | Specification Required (RFC 8126) |
| CDNI Capacity Limit Types   | `storage-objects`    | Count                                            | Specification Required (RFC 8126) |
| CDNI Capacity Limit Types   | `sessions`           | Count                                            | Specification Required (RFC 8126) |
| CDNI Capacity Limit Types   | `cache-size`         | Total bytes                                      | Specification Required (RFC 8126) |

## 4. Security, Privacy, and Platform Mapping

- **Security and Privacy**: Inherits Section 7 of RFC 8008 for FCI authentication, integrity, and exposure of internal capacity telemetry across CDN trust boundaries.
- **Mapping to `developing-today/code`**: Directly informs capacity-honest federation and multi-tier cache/blob delegation in `id-worlds` and `fleet` edge relays: separating long-TTL `maximum-soft`/`maximum-hard` capability advertisements from short-latency telemetry endpoints, enforcing logical-AND across heterogeneous resource bounds (`egress`, `requests`, `storage-size`, `cache-size`), and preserving multi-hop telemetry rollup when delegating across peers.
