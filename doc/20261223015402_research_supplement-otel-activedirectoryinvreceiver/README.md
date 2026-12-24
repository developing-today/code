# Research Supplement: OpenTelemetry Collector Contrib -- Windows Active Directory Inventory Receiver (`activedirectoryinvreceiver`)

- **Batch**: `21513-b562` (Track G, items `G745-G747`)
- **Primary References**:
  - [OpenTelemetry Ecosystem Explorer: Windows Active Directory Inventory Receiver](https://explorer.opentelemetry.io/collector/components/contrib/activedirectoryinvreceiver?type=receiver&version=0.160.0)
  - [OpenTelemetry Collector Contrib Go Package Index](https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib)
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Component Purpose and Platform Constraint

The Windows Active Directory Inventory Receiver (`activedirectoryinvreceiver`, part of `opentelemetry-collector-contrib`) collects directory inventory records from Microsoft Active Directory environments, including computer names, user names, email addresses, and location attributes. Unlike the companion `activedirectorydsreceiver` (which scrapes Domain Services performance counters as metrics), `activedirectoryinvreceiver` targets entity/asset inventory extraction and is strictly supported on Windows Server hosts.

## 2. Operational and Privacy Considerations

Because Active Directory inventory payloads include user names, email addresses, and organizational location metadata, deploying `activedirectoryinvreceiver` carries distinct operational constraints:

1. **Windows-Only Collector Deployment**: Collector pipelines enabling this receiver must be scheduled on Windows Server nodes with domain-read permissions; cross-platform Linux Collector builds cannot execute its Windows-specific directory queries.
2. **PII and Attribute Hygiene**: Downstream Collector processors (such as `attributes` or `transform` processors) should filter, hash, or redact sensitive user fields (like email addresses) before forwarding inventory telemetry to shared observability backends.
3. **Directory Load Bounding**: Inventory polling intervals should be tuned conservatively compared to high-frequency metric scrapers to avoid placing excessive LDAP/AD query load on domain controllers.

## 3. Relevance to developing-today/code

For `atlas` asset-inventory ingestion and `id` directory synchronization pipelines in `developing-today/code`:

1. Keep directory inventory collectors separated from high-frequency performance-counter scrapers so polling cadences and PII redaction rules can be governed independently.
2. Enforce explicit platform guards (Windows-only) in Collector configuration validators when validating multi-OS fleet configs.
