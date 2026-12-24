# Research Supplement: OpenTelemetry Collector Contrib -- `mongodbatlasreceiver`

- **Issue Tracking**: Refs #21513, Refs #18437, Refs #20785
- **Track / Slot**: Track G (`G697-G699`)
- **Primary Component**: `opentelemetry-collector-contrib/receiver/mongodbatlasreceiver`
- **Telemetry Signals**: Metrics (host, disk, database measurements), Logs (MongoDB Atlas audit/host logs and alert webhooks)
- **Producer Mode**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Scope and Architecture

`mongodbatlasreceiver` collects telemetry from MongoDB Atlas managed clusters via the MongoDB Atlas Administration API (`v1.0` / `v2` digest-authenticated REST endpoints) and optional HTTP webhook receivers for Atlas Alerts. Unlike `mongodbreceiver` (which connects directly to `mongod` instances over the wire protocol), `mongodbatlasreceiver` scrapes organization/project-scoped cloud APIs without requiring direct VPC peering into database nodes.

## 2. Configuration Schema

```yaml
receivers:
  mongodbatlas:
    public_key: ${env:ATLAS_PUBLIC_KEY}
    private_key: ${env:ATLAS_PRIVATE_KEY}
    granularity: PT1M
    collection_interval: 3m
    initial_delay: 1s
    retry_settings:
      enabled: true
      initial_interval: 5s
      max_interval: 30s
      max_elapsed_time: 5m
    alerts:
      enabled: true
      endpoint: 0.0.0.0:7707
      secret: ${env:ATLAS_ALERT_SECRET}
      mode: listen
      tls: {}
    logs:
      enabled: true
      projects:
        - name: prod-project
          include_clusters: ["cluster-primary"]
          access_logs:
            enabled: true
            poll_interval: 5m
```

### 2.1 Key Configuration Parameters

| Field                                                   | Default      | Semantics                                                                                                                              |
| :------------------------------------------------------ | :----------- | :------------------------------------------------------------------------------------------------------------------------------------- |
| `public_key` / `private_key`                            | Required     | MongoDB Atlas API Key pair used for HTTP Digest Authentication against `cloud.mongodb.com`.                                            |
| `granularity`                                           | `PT1M`       | ISO-8601 duration controlling Atlas measurement aggregation window (`PT10S`, `PT1M`, `PT5M`, `PT1H`, `P1D`).                           |
| `collection_interval`                                   | `3m`         | Scraper polling cadence; should be `>= granularity` to avoid redundant API calls and 429 throttling.                                   |
| `alerts.mode`                                           | `listen`     | `listen` opens an HTTP webhook endpoint verifying `X-MMS-Signature` HMAC-SHA1 with `alerts.secret`; `retrieve` polls Atlas alerts API. |
| `logs.projects[].include_clusters` / `exclude_clusters` | All clusters | Filter lists selecting which Atlas clusters have gzipped host/audit logs downloaded and parsed into OTel LogRecords.                   |

## 3. Telemetry Emitted

1. **Process / Host Metrics**: `mongodbatlas.process.cpu.*`, `mongodbatlas.process.memory.*`, `mongodbatlas.process.connections`, `mongodbatlas.process.opcounters.*`, `mongodbatlas.process.page_faults`, `mongodbatlas.process.replication.lag`, `mongodbatlas.process.tickets.*`.
2. **Disk Partition Metrics**: `mongodbatlas.disk.partition.iops.*`, `mongodbatlas.disk.partition.latency.*`, `mongodbatlas.disk.partition.space.*`, `mongodbatlas.disk.partition.utilization`.
3. **Database Metrics**: `mongodbatlas.db.size.*` (data, index, storage), `mongodbatlas.db.counts.*` (collections, objects, views).
4. **Resource Attributes**: `mongodb_atlas.org_name`, `mongodb_atlas.project_name`, `mongodb_atlas.project_id`, `mongodb_atlas.cluster_name`, `mongodb_atlas.process_port`, `mongodb_atlas.process_type_name`, `host.name`.

## 4. Operational Constraints and Failure Modes

- **API Rate Limits**: MongoDB Atlas enforces per-project/per-key request rate limits (HTTP 429). Large organizations with dozens of projects and sharded clusters should increase `collection_interval` (e.g., `3m`--`5m`), restrict `projects`/`include_clusters`, and keep `retry_settings.enabled: true`.
- **Log Download Bandwidth & Deduplication**: Atlas log endpoints serve gzipped log slices by `[startDate, endDate]`. Overlapping poll windows require watermark/timestamp tracking to prevent duplicate log ingestion.
- **Alert Webhook Security**: When `alerts.mode: listen` is active, always configure TLS and `alerts.secret` so the receiver validates `X-MMS-Signature` before accepting alert payloads.
- **Secrets Handling**: Never embed raw `public_key`, `private_key`, or `alerts.secret` values in checked-in configs; inject via environment variables or secret providers.

## 5. Implementation & Audit Checklist for Spec-Gen

- Validate ISO-8601 `granularity` against the Atlas supported enum (`PT10S`, `PT1M`, `PT5M`, `PT1H`, `P1D`) and ensure `collection_interval >= granularity`.
- Enforce HTTP Digest Auth with exponential backoff on `429` / `5xx` responses.
- Verify `alerts.secret` HMAC signature check on incoming webhook requests when `alerts.mode == "listen"`.
- Ensure resource attributes consistently tag `mongodb_atlas.org_name`, `mongodb_atlas.project_id`, and `mongodb_atlas.cluster_name` across metrics and logs.
