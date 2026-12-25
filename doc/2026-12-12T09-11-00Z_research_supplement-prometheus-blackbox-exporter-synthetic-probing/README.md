# Track G Supplement (G70-G72): Prometheus blackbox_exporter -- Outside-In Synthetic Probing & Alerting

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track G (Observability, Telemetry, Tracing, Logging & Reliability) -- `G70`, `G71`, `G72`
- **Created**: 2026-12-12T09:11:00Z

## 1. Scope & Motivation

Whitebox application metrics can show 100% healthy handlers while real users
are completely locked out by a broken DNS record, expired TLS certificate,
misconfigured load balancer, or firewall rule. Prometheus `blackbox_exporter`
provides outside-in synthetic probing across HTTP/HTTPS, DNS, TCP, ICMP, and
gRPC using the multi-target exporter pattern (`GET /probe?target=...&module=...`).

## 2. Multi-Target Architecture, Probers & Key Metrics (`G70`)

| Aspect                            | Behavior                                                                                                                      | Operational Detail                                                                                                                      |
| --------------------------------- | ----------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------- |
| **Multi-target `/probe` pattern** | Prometheus passes target URLs via relabeling (`__param_target` -> `instance`) instead of hardcoding targets in `blackbox.yml` | One stateless exporter deployment can probe hundreds of heterogeneous endpoints using reusable `module` definitions                     |
| **Supported probers**             | `http` (HTTP/HTTPS + TLS + body/header checks), `dns`, `tcp`, `icmp`, `grpc`                                                  | Exposes `probe_success`, `probe_duration_seconds`, phase timings (`probe_http_duration_seconds`), and `probe_ssl_earliest_cert_expiry`  |
| **Probe timeout coupling**        | Automatically derived from Prometheus `scrape_timeout` (minus a small network offset) unless capped lower in `blackbox.yml`   | Misaligned module vs. scrape timeouts cause silent scrape failures instead of clean `probe_success == 0`                                |
| **DNS resolution behavior**       | Resolves target hostnames on every probe without internal caching (except `unix` and literal IP targets)                      | High-frequency probing against many hostnames should point at a local caching resolver (e.g., `systemd-resolved` or NodeLocal DNSCache) |

Primary references:

- Prometheus `blackbox_exporter` Repository & Configuration Guide: https://github.com/prometheus/blackbox_exporter

## 3. Security & Privilege Pitfalls (`G71`)

- **SSRF Exposure Risk**: Because `blackbox_exporter` makes outbound network
  requests to any `target` parameter it receives, exposing port `9115` to
  untrusted networks turns it into an open SSRF/port-scanning proxy. Always
  bind internally and protect `/metrics`, `/probe`, and the web UI with
  `--web.config.file` TLS and authentication.
- **ICMP Privileges on Linux**: Avoid running the exporter as `root`; enable
  ICMP probes safely via `net.ipv4.ping_group_range` or `CAP_NET_RAW`.
- **Single-Vantage False Pages**: A single prober inside the same VPC/cluster
  misses external DNS/CDN failures, while a single external prober pages on
  local ISP blips. Require multi-vantage agreement or sustained `for:` windows
  before paging on-call.

## 4. Synthetic Monitoring Guidelines for ID (`G72`)

1. **Pair Whitebox SLOs with Outside-In `blackbox_exporter` Probes**: Monitor
   public ingress HTTP status, TLS certificate expiry (`probe_ssl_earliest_cert_expiry`),
   and authoritative DNS answers from outside the serving cluster.
2. **Never Expose `blackbox_exporter` Publicly**: Restrict network ingress to
   Prometheus scrapers and enable TLS + auth via `--web.config.file`.
3. **Use Local Caching DNS for High-Target Probers**: Avoid overwhelming
   upstream recursive resolvers when probing large target fleets on 15s-30s
   scrape intervals.
   | Aspect | Behavior | Operational Detail |
   | --- | --- | --- |
   | **Multi-target `/probe` pattern** | Prometheus passes target URLs via relabeling (`__param_target` -> `instance`) instead of hardcoding targets in `blackbox.yml` | One stateless exporter deployment can probe hundreds of heterogeneous endpoints using reusable `module` definitions |
   | **Supported probers** | `http` (HTTP/HTTPS + TLS + body/header checks), `dns`, `tcp`, `icmp`, `grpc` | Exposes `probe_success`, `probe_duration_seconds`, phase timings (`probe_http_duration_seconds`), and `probe_ssl_earliest_cert_expiry` |
   | **Probe timeout coupling** | Automatically derived from Prometheus `scrape_timeout` (minus a small network offset) unless capped lower in `blackbox.yml` | Misaligned module vs. scrape timeouts cause silent scrape failures instead of clean `probe_success == 0` |
   | **DNS resolution behavior** | Resolves target hostnames on every probe without internal caching (except `unix` and literal IP targets) | High-frequency probing against many hostnames should point at a local caching resolver (e.g., `systemd-resolved` or NodeLocal DNSCache) |
