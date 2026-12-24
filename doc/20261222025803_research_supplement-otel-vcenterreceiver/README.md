# Research Supplement: OpenTelemetry Collector Contrib `vcenterreceiver`

- **Batch / Track**: `21513-b519` / Track G (`G688-G690`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Source**: https://github.com/open-telemetry/opentelemetry-collector-contrib/tree/main/receiver/vcenterreceiver

## 1. Purpose and Collection Model

The OpenTelemetry Collector Contrib `vcenterreceiver` scrapes infrastructure and virtualization telemetry from VMware vCenter Server via the vSphere VIM/SOAP API (backed by the `govmomi` client library). It periodically queries vCenter inventory objects and real-time performance counters, emitting OpenTelemetry metrics annotated with resource attributes identifying the vSphere hierarchy.

## 2. Configuration Surface

Key configuration options:

- `endpoint`: Base URL of the target vCenter Server (e.g., `https://vcenter.example.internal`).
- `username` / `password`: vSphere credentials (provide via environment variables or secret mounts).
- `collection_interval` (default `2m`): Scrape cadence across vCenter inventory and performance counters.
- `tls`: Standard Collector TLS settings (`ca_file`, `cert_file`, `key_file`, `insecure_skip_verify`).
- `metrics` / `resource_attributes`: Per-metric and per-attribute enablement toggles to trim cardinality on large inventories.

## 3. Entity Scopes and Metric Families

`vcenterreceiver` emits metrics across five core vSphere entity scopes:

- **Clusters** (`vcenter.cluster.*`): Aggregate CPU/memory capacity, effective resources, and host/VM counts.
- **ESXi Hosts** (`vcenter.host.*`): CPU utilization, memory usage, disk latency/throughput, and network traffic.
- **Virtual Machines** (`vcenter.vm.*`): CPU usage and ready/wait time, memory usage and ballooning, disk latency/IOPS, and virtual NIC throughput.
- **Resource Pools** (`vcenter.resource_pool.*`): Allocated vs. consumed CPU and memory shares.
- **Datastores** (`vcenter.datastore.*`): Capacity, free space, disk usage, and I/O latency.

## 4. Operational Notes

- **Scrape Interval Sizing**: vCenter exposes 20-second real-time performance intervals, but querying large inventories too aggressively increases vCenter `vpxd` CPU and session load. Keep `collection_interval` at `1m` to `2m` or disable unused optional metrics.
- **Least Privilege**: Create a dedicated read-only vSphere service account scoped strictly to the monitored datacenters and clusters.
