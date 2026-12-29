# Research Supplement: IETF RFC 3887 -- Message Tracking Query Protocol (MTQP)

- **Batch / Cells**: `21513-b636` (Track E: `E841-E843`)
- **Primary Source**: T. Hansen (AT&T Laboratories), _Message Tracking Query Protocol_, IETF RFC 3887 (Proposed Standard, September 2004, DOI `10.17487/RFC3887`) -- https://www.rfc-editor.org/info/rfc3887
- **Related Registry**: IANA MTQP Options Registry -- https://www.iana.org/assignments/mtqp-options
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Position in the IETF Message Tracking Suite

RFC 3887 is the query-protocol component of the four-document IETF Message Tracking suite published in September 2004:

- **RFC 3885**: SMTP Service Extension for Message Tracking (`MTRK` ESMTP extension, `ENVID`, and authenticator propagation).
- **RFC 3886**: Extensible Message Format for Message Tracking Responses (`message/tracking-status` MTSN media type).
- **RFC 3887**: Message Tracking Query Protocol (**MTQP**), enabling a Tracking User Agent (TUA) to query a Message Tracking Server over TCP.
- **RFC 3888**: Message Tracking Model and Requirements.

## 2. Transport, Commands, and Session Flow

- **Default Port**: TCP port **1038** (`mtqp`).
- **Greeting and Capabilities**: Upon connection, the server sends a greeting listing supported MTQP options (registered in the IANA MTQP Options Registry, including `STARTTLS`).
- **Core Commands**:
  - `OPTION` / `STARTTLS`: Negotiate transport-layer TLS encryption before transmitting authenticators or tracking queries.
  - `TRACK <envid> <authenticator>`: Query the delivery status of a previously submitted message identified by its RFC 3885 `ENVID` and secret authenticator `A`.
  - `COMMENT` / `NOOP` / `QUIT`: Session maintenance and clean teardown.
- **Response Format**: Successful `TRACK` responses return a `message/tracking-status` payload (RFC 3886) reporting per-recipient status actions (`delivered`, `delayed`, `failed`, `relayed`, `expanded`, `transferred`, `opaque`).

## 3. Chaining vs. Referrals Across Administrative Domains

When a message has traversed multiple MTAs:

- **Server Chaining**: The queried Tracking Server acts as an MTQP client to the downstream MTA's Tracking Server, aggregates or relays the downstream `message/tracking-status` block, and returns the combined result to the TUA.
- **Server Referrals**: The queried Tracking Server returns a `transferred` / referral response identifying the next-hop Tracking Server (DNS/SRV lookup or host) so the TUA can directly query the downstream server if policy permits.

## 4. Authorization and Privacy Model

To prevent unauthorized third parties from probing message delivery status or harvesting recipient addresses:

- At SMTP submission (RFC 3885), the sender generates a random secret authenticator `A` and transmits `B = SHA-1(A)` in the `MTRK` parameter.
- Each MTA stores `B` alongside the message's `ENVID` and tracking log.
- When querying via MTQP `TRACK`, the TUA supplies `A` (protected in transit by `STARTTLS`); the Tracking Server computes `SHA-1(A)` and verifies equality with the stored `B` before releasing any `message/tracking-status` data.

## 5. Implementation Checklist

- **TLS enforcement**: Require `STARTTLS` before accepting `TRACK` commands carrying cleartext authenticators `A`.
- **Constant-time verification**: Hash the presented `A` and compare against stored `B` in constant time; return uniform not-found/unauthorized errors to avoid `ENVID` enumeration.
- **Bounded chaining**: Enforce hop limits and per-hop timeouts when chaining MTQP queries to downstream servers to prevent amplification or loop deadlocks.
