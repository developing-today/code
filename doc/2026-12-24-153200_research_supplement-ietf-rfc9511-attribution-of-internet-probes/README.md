# IETF RFC 9511: Attribution of Internet Probes

- Track / Matrix Cells: Track I (I856-I858)
- Batch: 21513-b649 (code-producer-seat)
- References: Refs #21513, Refs #18437, Refs #20785
- Primary Source: https://www.rfc-editor.org/info/rfc9511/ (E. Vyncke, B. Donnet, et al., November 2023)

## Scope and Operational Security Goal

RFC 9511 defines operational practices for attributing active Internet measurement probes so network operators receiving unexpected traffic can identify the measurement campaign, verify its intent, and reach a contact address or opt-out procedure.

## Out-of-Band vs. In-Band Attribution Mechanisms

RFC 9511 describes two complementary attribution patterns:

1. Out-of-band attribution via reverse DNS: operators publish descriptive DNS records for probe source addresses and serve a structured probe description file describing the measurement activity.
2. In-band attribution: probes carry a Probe Description URI directly inside the probe packet payload (as used in prior measurement systems such as JAMES), enabling immediate lookup without requiring reverse DNS resolution.

## Probe Description File Structure

The probe description text format mirrors the field-based conventions used in RFC 9116 (`security.txt`), including:

- `Canonical`: the canonical URI for the measurement description file (for example, `https://example.net/measurement.txt`).
- `Contact`: a contact URI (such as `mailto:lab@example.net`) for reporting issues or requesting exclusion.
- `Expires`: an explicit validity timestamp (ISO 8601 / RFC 3339 format) bounding how long the attribution record remains current.

## Relevance to Network Operations and Transparency

- Active network discovery, health probes, and telemetry scanners operating across third-party networks should publish both reverse-DNS metadata and an expiring contactable probe description record to reduce false-positive abuse reports and support transparent opt-out workflows.
