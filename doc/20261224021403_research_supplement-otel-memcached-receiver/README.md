# Research Supplement: OpenTelemetry Collector Contrib Memcached Receiver (`memcachedreceiver`)

- **Batch**: `21513-b611` (`Track G`, cells `G808-G810`)
- **Tracking**: Refs #21513, Refs #18437, Refs #20785
- **Primary Sources**:
  - OpenTelemetry Collector Contrib `memcachedreceiver` Metrics Documentation -- https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/memcachedreceiver/documentation.md
  - OpenTelemetry Ecosystem Explorer (`memcachedreceiver`) -- https://explorer.opentelemetry.io/collector/components/contrib/memcachedreceiver?type=receiver&version=0.160.0

## 1. Purpose and Scrape Mechanism

The `memcachedreceiver` component in `opentelemetry-collector-contrib` (`receiver/memcachedreceiver`) periodically connects to a Memcached instance and executes the Memcached `stats` command to emit OpenTelemetry metrics. Individual metrics are emitted by default and can be selectively disabled via `metrics: <metric_name>: enabled: false`.

## 2. Default Metrics and UCUM Units

All default metrics carry `Development` stability and UCUM-compliant units:

- **Memory and Item Inventory**:
  - `memcached.bytes` (`By`, Int Gauge): current bytes used to store cached items.
  - `memcached.current_items` (`{items}`, Int Cumulative Non-Monotonic Sum): items currently stored in cache.
  - `memcached.evictions` (`{evictions}`, Int Cumulative Monotonic Sum): evicted items due to memory pressure.
- **Commands and Cache Efficiency**:
  - `memcached.commands` (`{commands}`, Int Cumulative Monotonic Sum, attribute `command`: `get`, `set`, `flush`, `touch`).
  - `memcached.operations` (`{operations}`, Int Cumulative Monotonic Sum, attributes `type`: `hit` / `miss`, `operation`: `increment`, `decrement`, `get`).
  - `memcached.operation_hit_ratio` (`%`, Double Gauge, 0.0--100.0, attribute `operation`: `increment`, `decrement`, `get`).
- **Connections, Threads, CPU, and Network**:
  - `memcached.connections.current` (`{connections}`, Int Non-Monotonic Sum) and `memcached.connections.total` (`{connections}`, Int Monotonic Sum).
  - `memcached.threads` (`{threads}`, Int Non-Monotonic Sum): worker thread count.
  - `memcached.cpu.usage` (`s`, Double Monotonic Sum, attribute `state`: `system`, `user`).
  - `memcached.network` (`By`, Int Monotonic Sum, attribute `direction`: `sent`, `received`).
