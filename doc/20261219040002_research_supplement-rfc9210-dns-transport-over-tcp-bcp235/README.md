# Research Supplement: RFC 9210 (BCP 235) DNS Transport over TCP (E499-E501)

- **Story**: `Refs #21513` (`Refs #18437`, `Refs #20785`)
- **Batch / Cells**: `21513-b377` / `E499-E501` (Track E)
- **Primary Sources**:
  - IETF RFC 9210 (BCP 235), _DNS Transport over TCP - Operational Requirements_, J. Kristoff, D. Wessels (March 2022): https://www.rfc-editor.org/info/rfc9210/
  - IETF Datatracker Draft Record (`draft-ietf-dnsop-dns-tcp-requirements-15`): https://datatracker.ietf.org/doc/draft-ietf-dnsop-dns-tcp-requirements/15/

## 1. Scope and Standards Alignment

RFC 9210 (BCP 235) establishes the operational Best Current Practice of permitting DNS messages over TCP across the Internet, updating RFC 1123 and RFC 1536 and aligning operational expectations with the implementation requirements in RFC 7766. Its scope covers both unencrypted DNS over TCP (port 53) and encrypted DNS over TLS (DoT) sessions.

## 2. Core Operational Requirements

- **Servers and Forwarders**: DNS servers (including authoritative servers, recursive resolvers, and forwarders) MUST support and service TCP for receiving queries so clients can reliably retrieve answers exceeding UDP payload or PMTU limits.
- **Clients**: DNS clients MUST support TCP for sending queries so they can retry truncated UDP (`TC=1`) responses as needed.
- **Connection Tuning**: Open-source DNS implementations typically configure TCP idle timeouts between 2 and 30 seconds, with **10 seconds** noted as a reasonable default in most deployments. Per-source connection limits should be raised when clients are aggregated behind shared subnets/NATs or when most traffic runs over persistent TCP or TLS sessions.

## 3. Risks of Filtering DNS over TCP

RFC 9210 Section 5 explicitly warns that networks filtering DNS over TCP risk losing access to significant portions of the DNS namespace:

- Large DNSSEC-signed responses (`DNSKEY`, `RRSIG`, multi-record RRsets), large `TXT`/`SVCB` answers, and responses under Response Rate Limiting (RRL) rely on TCP fallback.
- Blocking TCP/53 at firewalls or middleboxes is classified as harmful and contrary to safe, reliable Internet operation.

## 4. Architecture and Verification Notes

- Audit firewall, load-balancer, and anycast VIP rules to guarantee parity between UDP/53 and TCP/53 reachability.
- Monitor TCP connection table saturation, idle-timeout tuning, and `TC=1` retry success rates under DNSSEC and large-response workloads.
  - IETF RFC 9210 (BCP 235), *DNS Transport over TCP - Operational Requirements*, J. Kristoff, D. Wessels (March 2022): https://www.rfc-editor.org/info/rfc9210/
