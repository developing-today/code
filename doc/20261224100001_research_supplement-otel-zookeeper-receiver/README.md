# OpenTelemetry Collector `zookeeperreceiver` Configuration and `mntr` Scraping

- **Track / Cells**: Track G (`G826-G828`)
- **Batch**: `21513-b626`
- **Primary Source**:
  - [OpenTelemetry Collector Contrib -- ZooKeeper Receiver README](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/zookeeperreceiver/README.md)

## Overview

The `zookeeperreceiver` in `opentelemetry-collector-contrib` collects operational metrics from an Apache ZooKeeper instance by issuing the four-letter word `mntr` command over TCP and converting the returned key-value pairs into OpenTelemetry metrics.

## Prerequisite and Configuration

- **ZooKeeper prerequisite**: The `mntr` four-letter word command must be explicitly allowlisted in the target ZooKeeper server configuration (`4lw.commands.whitelist`) so the receiver can query metrics.
- **Receiver settings**:
  ```yaml
  receivers:
    zookeeper:
      endpoint: localhost:2181
      timeout: 10s
      initial_delay: 1s
  ```
  - **`endpoint`** (default `localhost:2181`): Target ZooKeeper `host:port` endpoint.
  - **`timeout`** (default `10s`): Maximum duration allowed for each `mntr` scrape request to complete.
  - **`initial_delay`** (default `1s`): Startup wait period before executing the first collection cycle.

## Relevance to `developing-today/code`

Documents the exact `mntr` allowlist prerequisite and scraper timeout/endpoint configuration for ZooKeeper observability pipelines using the OpenTelemetry Collector Contrib distribution.
