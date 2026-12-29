# RFC 9808: Content Delivery Network Interconnection (CDNI) Capacity Capability Advertisement Extensions

## 1. Document Metadata

- **Identifier:** RFC 9808
- **Title:** Content Delivery Network Interconnection (CDNI) Capacity Capability Advertisement Extensions
- **Status:** Proposed Standard (July 2025)
- **Authors:** A. Ryan, B. Rosenblum, N. Sopher
- **Working Group / Area:** IETF CDNI, Web and Internet Transport (WIT) Area
- **Canonical Reference:** https://www.rfc-editor.org/info/rfc9808/
- **Supplements:** RFC 8008 (CDNI Request Routing: Footprint and Capabilities Semantics)

## 2. Purpose and Operational Semantics

RFC 9808 extends the CDNI Footprint & Capabilities Advertisement interface (FCI) defined in RFC 8008 so a downstream CDN (dCDN) can advertise its current and maximum delivery capacities to an upstream CDN (uCDN). Two new CDNI Payload Types are defined:

1. `FCI.Telemetry`: Advertises telemetry sources and metric definitions that the uCDN can query or reference to observe live dCDN utilization.
2. `FCI.CapacityLimits`: Advertises hard and soft capacity thresholds (optionally bound to footprints and telemetry sources) for egress, request rates, storage, sessions, and cache size.

Key semantic rules:

- **Advisory Not-to-Exceed (NTE) feedback:** Advertised limits represent advisory upper bounds from the dCDN to the uCDN, not a capacity reservation or service-level guarantee.
- **Freshness and TTL:** Time-to-live for advertised capacity and telemetry objects is conveyed by the transport layer (for example, HTTP `Cache-Control` headers) or established out-of-band between CDNs.
- **Logical AND across footprints:** When multiple `CapacityLimit` objects apply to a request or footprint scope, they are evaluated with logical AND semantics; all applicable limits constrain delegation concurrently.

## 3. FCI.Telemetry Payload Type

The `FCI.Telemetry` FCI Capability Object carries a JSON object with a mandatory `sources` property containing an array of Telemetry Source objects.

### 3.1 Telemetry Source Object Fields

| Field           | Type                    | Mandatory | Semantics                                                                                                       |
| :-------------- | :---------------------- | :-------- | :-------------------------------------------------------------------------------------------------------------- |
| `id`            | String                  | Yes       | Unique and consistent identifier for the telemetry source within the dCDN scope.                                |
| `type`          | String                  | Yes       | Telemetry source type registered in the `CDNI Telemetry Source Types` IANA registry (initial value: `generic`). |
| `metrics`       | Array of Metric objects | Yes       | List of metrics exposed by this telemetry source.                                                               |
| `configuration` | JSON Object             | No        | Optional type-specific configuration parameters for accessing or interpreting the telemetry source.             |

### 3.2 Metric Object Fields

| Field              | Type             | Mandatory | Semantics                                                                                                           |
| :----------------- | :--------------- | :-------- | :------------------------------------------------------------------------------------------------------------------ |
| `name`             | String           | Yes       | Unique and consistent metric name within the parent telemetry source.                                               |
| `time-granularity` | Unsigned integer | No        | Sampling or aggregation window in seconds.                                                                          |
| `data-percentile`  | Unsigned integer | No        | Statistical percentile reported for the metric. When absent, the metric MUST be interpreted as the arithmetic mean. |
| `latency`          | Unsigned integer | No        | Expected reporting delay in seconds between measurement and availability.                                           |

## 4. FCI.CapacityLimits Payload Type

The `FCI.CapacityLimits` FCI Capability Object carries a JSON object with a mandatory `limits` property containing an array of `CapacityLimit` objects.

### 4.1 CapacityLimit Object Fields

| Field              | Type                  | Mandatory | Semantics                                                                                                                                        |
| :----------------- | :-------------------- | :-------- | :----------------------------------------------------------------------------------------------------------------------------------------------- |
| `limit-type`       | String                | Yes       | Capacity dimension from the `CDNI Capacity Limit Types` IANA registry.                                                                           |
| `id`               | String                | No        | Optional unique identifier for the limit entry.                                                                                                  |
| `maximum-hard`     | Unsigned integer      | Yes       | Hard Not-to-Exceed upper limit in the units defined by `limit-type`.                                                                             |
| `maximum-soft`     | Unsigned integer      | No        | Soft warning threshold in the same units. MUST be strictly less than `maximum-hard`; if omitted or invalid, it defaults to `maximum-hard`.       |
| `current`          | Unsigned integer      | No        | Current utilization snapshot. Inline reporting via `current` is NOT RECOMMENDED due to FCI caching lag; prefer referencing a `telemetry-source`. |
| `telemetry-source` | Object `{id, metric}` | No        | Binding to a telemetry source `id` and `metric` name advertised in `FCI.Telemetry` for live utilization tracking.                                |

### 4.2 Registered Capacity Limit Types

RFC 9808 establishes the `CDNI Capacity Limit Types` IANA registry under the Specification Required policy (RFC 8126) with six initial entries:

| Limit Type        | Unit                | Description                                     |
| :---------------- | :------------------ | :---------------------------------------------- |
| `egress`          | Bits per second     | Aggregate outbound network bandwidth capacity.  |
| `requests`        | Requests per second | Aggregate HTTP/content request rate capacity.   |
| `storage-size`    | Total bytes         | Total persistent storage capacity in bytes.     |
| `storage-objects` | Count               | Maximum number of stored content objects.       |
| `sessions`        | Count               | Maximum number of concurrent delivery sessions. |
| `cache-size`      | Total bytes         | Total cache storage capacity in bytes.          |

## 5. IANA Considerations

- Registers `FCI.Telemetry` and `FCI.CapacityLimits` in the `CDNI Payload Types` registry.
- Creates the `CDNI Telemetry Source Types` registry (initial entry: `generic`).
- Creates the `CDNI Capacity Limit Types` registry (Specification Required per RFC 8126) with the six initial limit types listed in Section 4.2.

## 6. Security Considerations

RFC 9808 inherits the FCI security model from RFC 8008 Section 7. Implementations should protect confidentiality and integrity of capacity advertisements in transit because capacity limits and telemetry bindings expose sensitive operational scale and utilization posture of the dCDN.
