# RFC 6891 (STD 75): Extension Mechanisms for DNS (EDNS(0))

- **Batch**: `21513-b294` (`Track E`, cells `E388`-`E390`)
- **Primary Sources**:
  - [RFC 6891: Extension Mechanisms for DNS (EDNS(0))](https://www.rfc-editor.org/info/rfc6891/) (April 2013, J. Damas, M. Graff, P. Vixie; obsoletes RFC 2671 and RFC 2673)
  - [STD 75](https://www.rfc-editor.org/info/std75/) (Internet Standard)

## 1. OPT Pseudo-RR Wire Contract (E388)

RFC 6891 standardizes EDNS(0) via the **OPT pseudo-RR** (RR type `41`), placed anywhere in the Additional section of a DNS message:

- **Transaction-scoped control metadata**: An OPT record carries no DNS zone data; it conveys per-transaction parameters between requestor and responder.
- **Mandatory echo & non-caching**: If a request includes an OPT record, a compliant responder MUST include an OPT record in its response. OPT records MUST NOT be cached, forwarded verbatim across hops, or stored in/loaded from master zone files.
- **Header field repurposing**: In the OPT fixed header, `NAME` is `0` (root), `CLASS` carries the sender's UDP payload size (in octets), and `TTL` encodes the 8-bit `EXTENDED-RCODE`, 8-bit `VERSION` (currently `0`), the `DO` (DNSSEC OK) flag bit, and 15 `Z` bits (zeroed by senders, ignored by receivers).
- **Order-independent option tuples**: RDATA holds zero or more `{OPTION-CODE, OPTION-LENGTH, OPTION-DATA}` tuples. Option ordering is undefined and MUST NOT change semantics when multiple options interact.

## 2. UDP Payload Sizing, Fallback, and Fragmentation (E389)

- **Fragmentation avoidance**: Announcing overly large UDP payload sizes can trigger IP fragmentation, which middleboxes frequently drop, leading to unproductive retransmissions. Conversely, announcing overly small sizes forces premature TCP fallback and increases server connection load.
- **EDNS fallback**: When a requestor detects that a remote responder does not support EDNS(0), it MAY retry without an OPT record and MAY cache that non-support knowledge briefly to avoid repeated fallback delays.
- **Version negotiation**: Responders receiving an unsupported EDNS version return `BADVERS` (extended RCODE 16) with their highest supported version in the OPT header.

## 3. IANA Registries & Protocol Hygiene (E390)

- **Option code governance**: EDNS Option Codes are allocated via IANA Expert Review (with `65535` reserved for future expansion). New EDNS flags and EDNS version numbers require IETF Standards Action; RFC 6891 advises preferring Option Codes over scarce flag bits whenever possible.
- **Deprecation of Binary Labels**: RFC 6891 obsoletes RFC 2673 and marks Binary Labels as Historic in the DNS Label Types registry.
- **Engineering takeaways for `developing-today/code`**:
  - Strip and regenerate OPT records at proxy/resolver boundaries rather than caching or forwarding raw Additional sections.
  - Parse OPT RDATA tuples in an order-independent pass and bound UDP payload advertisement to avoid IP fragmentation while supporting clean TCP fallback.

Refs #21513
Refs #18437
Refs #20785
