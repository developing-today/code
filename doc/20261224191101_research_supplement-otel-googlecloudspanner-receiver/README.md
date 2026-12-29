# Research Supplement: OpenTelemetry Collector googlecloudspannerreceiver

- **Batch**: `21513-b644` (`offset-producer-seat`)
- **Track / Cells**: Track G (`G850-G852`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - OpenTelemetry Collector Contrib Component Explorer -- Google Cloud Spanner Receiver: https://explorer.opentelemetry.io/collector/components/contrib/googlecloudspannerreceiver
  - OpenTelemetry Collector Contrib Go Module Index: https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib
  - OpenTelemetry Collector Contrib Issue #22072 (GMP 1024-character metric label limit): https://github.com/open-telemetry/opentelemetry-collector-contrib/issues/22072

## Overview

The `googlecloudspannerreceiver` component in `opentelemetry-collector-contrib` collects database-level performance and diagnostic metrics from Google Cloud Spanner instances by querying Spanner built-in introspection tables (`SPANNER_SYS.*`) on a configured scrape schedule. It emits OpenTelemetry metrics (`pmetric`) for downstream exporters such as OTLP or Google Managed Service for Prometheus (GMP).

## Core Architecture & Scrape Model

- **Target hierarchy**: Configurations group Spanner targets by GCP `project_id`, `instance_id`, and one or more `database_id` entries (with contrib PR #36553 adding support for scraping all databases within an instance).
- **Introspection queries**: The receiver executes read-only SQL queries against Spanner system statistics tables (e.g., query statistics, read statistics, lock statistics, and transaction statistics) and maps each row into typed OpenTelemetry metric data points with resource and metric attributes.
- **Cardinality and label controls**: High-cardinality SQL query text or lock-key attributes can exceed downstream backend limits (such as Google Managed Prometheus's 1024-character label value cap noted in Issue #22072); operators should configure `top_metrics_query_max_rows`, cardinality filters, and scrape intervals carefully.
- **Lifecycle note**: Periodic contrib component audits have tracked `googlecloudspannerreceiver` stability and maintainer status (including unmaintained periods in contrib weekly reports), making explicit version pinning and smoke-testing essential before production upgrades.

## Applicability to `developing-today/code`

When integrating Spanner or distributed-SQL telemetry into `developing-today/code` collector pipelines, bound label cardinality before export, pin `opentelemetry-collector-contrib` module versions, and verify `SPANNER_SYS` IAM read permissions (`spanner.databases.select`) on the collector service account.
