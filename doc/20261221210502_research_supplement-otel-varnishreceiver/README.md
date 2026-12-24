# Research Supplement: OpenTelemetry Collector Contrib `varnishreceiver`

- **Batch / Cell**: `21513-b508` / Track G (`G673-G675`)
- **Primary Reference**: OpenTelemetry Collector Contrib -- `varnishreceiver` (`https://github.com/open-telemetry/opentelemetry-collector-contrib/tree/main/receiver/varnishreceiver`)
- **Related Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Collection Mechanism

`varnishreceiver` is a metrics-only OpenTelemetry Collector receiver that monitors a local **Varnish HTTP Cache** instance by periodically invoking the `varnishstat` CLI (`varnishstat -j` JSON output) against Varnish's shared-memory log (VSM) directory rather than querying an HTTP stats endpoint.

Because it reads Varnish's shared-memory counters via `varnishstat`, the collector must run either on the same host as `varnishd` or as a sidecar container sharing the Varnish working directory (`/var/lib/varnish/<instance>`) with access to the `varnishstat` binary.

## 2. Configuration Parameters

```yaml
receivers:
  varnish:
    cache_dir: /var/lib/varnish/default
    exec_path: /usr/bin/varnishstat
    collection_interval: 10s
```

- **`cache_dir`** (string, optional): Path to the Varnish working/instance directory (passed via `-n` to `varnishstat`; defaults to the host's default Varnish instance).
- **`exec_path`** (string, default `/usr/bin/varnishstat`): Path to the `varnishstat` executable.
- **`collection_interval`** (duration, default `10s`): Scraper polling cadence.
- **`metrics`**: Standard `metadata.yaml` per-metric enable/disable toggles.

## 3. Emitted Metric Families

- **Cache performance**: `varnish.cache.hit`, `varnish.cache.miss`, `varnish.cache.hitpass`, `varnish.cache.nuked` (evictions), `varnish.object.count`, and `varnish.object.expired`.
- **Client & session activity**: `varnish.client.request.count`, `varnish.client.drop.count`, `varnish.session.count` (opened, closed, failed, dropped).
- **Backend health & pooling**: `varnish.backend.request.count`, `varnish.backend.connection.count` (new, reused, failed, unhealthy).
- **Worker threads**: `varnish.thread.count`, `varnish.thread.operation.count` (created, failed, limited, queued).

## 4. Deployment and Security Considerations

- **Permissions**: The collector user needs read access to the Varnish VSM files (typically membership in the `varnish` group on Linux) and execute permission on `varnishstat`.
- **Containerized deployments**: Avoid running `varnishstat` across mismatched Varnish major versions between the Varnish container and the Collector sidecar; VSM binary layout changes across major Varnish releases can cause `varnishstat` read failures.
