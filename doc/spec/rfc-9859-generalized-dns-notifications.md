# RFC 9859: Generalized DNS Notifications

- **RFC**: [RFC 9859](https://www.rfc-editor.org/info/rfc9859/)
- **Status**: Proposed Standard
- **Published**: September 2025
- **Working Group / Area**: DNSOP (Domain Name System Operations) / OPS
- **Authors**: J. Stenstam, P. Thomassen, J. Levine
- **Tracking**: Refs #21513, Refs #18437, Refs #20785 (Track H, H940-H942)

## 1. Purpose and Security Model (Sections 1 and 5)

RFC 9859 generalizes DNS `NOTIFY` (RFC 1996) beyond `NOTIFY(SOA)` zone transfer
hints to trigger prompt parent-side delegation maintenance checks -- initially
`NOTIFY(CDS)` for `CDS`/`CDNSKEY` DS updates and DNSSEC bootstrapping
(RFC 7344, RFC 8078, RFC 9615) and `NOTIFY(CSYNC)` for NS/glue synchronization
(RFC 7477).

- **Hint-Only Semantics**: Notifications only hasten the timing of an existing
  verification workflow; they NEVER bypass or alter parent-side validation
  rules.
- **No New DNS Protocol Messages**: Uses existing DNS `NOTIFY` formatting with
  `qtype` set to `CDS` or `CSYNC`.

## 2. DSYNC Resource Record Type (Sections 2 and 6.1-6.3)

- **IANA RR Type**: `DSYNC`, Value **`66`** (`Endpoint discovery for
  delegation synchronization`).
- **Underscored Node Name**: `_dsync` (registered for RR type `DSYNC` per
  RFC 8552).
- **Wire Format (RDATA)**:
  - `RRtype` (16-bit): Target generalized NOTIFY RR type (`CDS` or `CSYNC`).
  - `Scheme` (8-bit): Contact mode (`0` = Null scheme/no-op, ignored; `1` =
    `NOTIFY` over conventional DNS transport; `2-127` Unassigned; `128-255`
    Private Use).
  - `Port` (16-bit unsigned, network byte order; `0` ignored by consumers).
  - `Target` (uncompressed FQDN): MUST resolve to one or more address records.
- **Presentation Format Example**:
  `IN DSYNC CDS NOTIFY 5359 cds-scanner.example.net.`
- **IANA Registry**: `DSYNC: Location of Synchronization Endpoints` (Expert
  Review).

## 3. Publication and Endpoint Discovery (Sections 3 and 4.1)

Parent operators MUST publish `DSYNC` records under `_dsync.<parent>` with at
most one `DSYNC` record per `(RRtype, Scheme)` pair (DNSSEC signing
RECOMMENDED):

- **Wildcard Method**: `*._dsync.example. IN DSYNC CDS NOTIFY <port> <target>`
- **Child-Specific Method**: `child._dsync.example. IN DSYNC CDS NOTIFY <port> <target>`
- **Apex Fallback (NOT RECOMMENDED)**: `_dsync.example.` when wildcards cannot
  be published.

### 3.1 Discovery Algorithm (Section 4.1)
1. Insert `_dsync` after the first label of the child delegation owner name and
   query `DSYNC` (validating DNSSEC if enabled).
2. If positive, return the `DSYNC` RRset.
3. If negative and the response SOA shows the parent is more than one label
   away, re-insert `_dsync` immediately before the inferred parent zone labels
   and retry step 1.
4. Otherwise, if labels remain before `_dsync`, strip them (querying
   `_dsync.<parent>`) and retry step 1; if still negative, return null.

## 4. Sending, Error Reporting, and Processing Rules (Sections 4.2-4.3, 5)

- **Single-Child Scope**: A `NOTIFY` message MUST carry changes for at most one
  child zone; receivers MUST discard notifications carrying payloads for
  multiple child zones.
- **Publication Delay**: Child operators are RECOMMENDED to delay sending
  `NOTIFY` until all authoritative servers serve a consistent public view.
- **Asynchronous Error Reporting (Section 4.2.1)**: Senders MAY include the
  EDNS0 `Report-Channel` option (RFC 9567) to request asynchronous Extended DNS
  Error (EDE, RFC 8914) report queries (e.g., EDE 6 DNSSEC Bogus, EDE 15
  Blocked). The agent domain MUST be subordinate or equal to one of the child's
  delegation `NS` hostnames in the parent zone to prevent unsolicited third-party
  queries.
- **Adaptive Scanning**: Successful NOTIFY-triggered checks allow parents to
  reduce periodic scanning frequency (e.g., weekly) and revert to default
  scanning if a later unnotified change is detected via scan.
- **Rate Limiting (Section 5)**: Receivers MUST implement rate limiting
  (RECOMMENDED independently by source IP address and notified zone name) to
  mitigate garbage notifications and encrypted-transport query amplification.
