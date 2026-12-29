# Research Supplement: OpenTelemetry Collector Contrib -- TLS Check Receiver (`tls_check` / `tlscheckreceiver`)

- **Track / Slice**: Track G (G643-G645)
- **Batch**: `21513-b485` (`offset-producer-seat`)
- **Base Commit**: `0b76babe884f7f9362155acf8bda78329afb481a`
- **Issue References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: OpenTelemetry Collector Contrib, _TLS Check Receiver_ ([documentation.md](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/tlscheckreceiver/documentation.md)); Go package reference ([pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/receiver/tlscheckreceiver](https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/receiver/tlscheckreceiver)); component reference ([otel.fyi/components/receiver/tlscheckreceiver](https://otel.fyi/components/receiver/tlscheckreceiver))

## 1. Component Identity and Emitted Metrics

The TLS Check Receiver monitors X.509 certificate expiration for network endpoints or local certificate files. Its component type was renamed from `tlscheck` to **`tls_check`** (with `tlscheck` retained as a deprecated alias).

| Metric / Attribute                         | Semantics                                                                                                              |
| ------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------- |
| **`tlscheck.time_left`** (Gauge, unit `s`) | Seconds remaining until the certificate's `NotAfter` timestamp; becomes **negative** once the certificate has expired. |
| `tlscheck.target`                          | Target identifier (network endpoint or file path).                                                                     |
| `tlscheck.x509.issuer`                     | Certificate issuer distinguished name.                                                                                 |
| `tlscheck.x509.cn`                         | Certificate subject Common Name (CN).                                                                                  |
| `tlscheck.x509.san`                        | Certificate Subject Alternative Names (SANs).                                                                          |
| `tlscheck.x509.fingerprint`                | Certificate fingerprint.                                                                                               |

## 2. Target Configuration Modes and Options

Each configured target specifies **either** a network `endpoint` **or** a local `file_path` (these two fields are mutually exclusive):

1. **Network endpoint mode (`endpoint`)**:
   - Connects over TLS to inspect presented certificates; `dialer.timeout` defaults to **`10s`**.
2. **Local file mode (`file_path`)**:
   - Supports `file_format` values `auto`, `pem`, `jks`, and `pkcs12`. Under `auto`, format is inferred from the filename extension (`.jks` -> JKS, `.p12`/`.pfx` -> PKCS12, otherwise PEM).
   - Accepts a masked `password` field for encrypted JKS/PKCS12 keystores.
   - Missing or unreadable files log errors and increment **`otelcol_scraper_errored_metric_points`**.
3. **Chain scraping (`scrape_all_certs`)**:
   - Defaults to **`false`** (scrapes only the leaf certificate).
   - Setting `scrape_all_certs: true` scrapes the full presented certificate chain (or all JKS aliases), exposing intermediate CA expiration alongside leaf expiration.

## 3. Explicit Security and Verification Boundaries

- **Expiration monitoring only**: `tls_check` explicitly does **not** perform hostname verification, certificate chain/path validation, or CRL/OCSP revocation checks.
- **Complementary observability**: Pair `tls_check` with active end-to-end TLS/HTTP synthetic checks when trust-store validation, SNI/hostname matching, or revocation status must also be alerted on.
