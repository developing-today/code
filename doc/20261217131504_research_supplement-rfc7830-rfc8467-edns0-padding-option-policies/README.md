# RFC 7830 & RFC 8467: EDNS(0) Padding Option (Code 12) and Block-Length Padding Policies for Encrypted DNS

- **Track / Cells**: Track E (`E397`-`E399`)
- **Batch / Seat**: `21513-b300` (`code-producer-seat`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Sources**:
  - [RFC 7830: The EDNS(0) Padding Option](https://www.rfc-editor.org/info/rfc7830/)
  - [RFC 8467: Padding Policies for Extension Mechanisms for DNS (EDNS(0))](https://www.rfc-editor.org/info/rfc8467/)

## 1. Wire Format and Receiver Semantics (RFC 7830)

Encrypting DNS over TLS (RFC 7858), HTTPS (RFC 8484), or QUIC (RFC 9250) conceals query names and answers, yet passive observers can still fingerprint domains via packet-length traffic analysis. RFC 7830 (May 2016; Mayrhofer, DPRIVE WG) defines the EDNS(0) **Padding** option inside the OPT pseudo-RR (RFC 6891):

- **OPTION-CODE**: `12` (`Padding`).
- **OPTION-LENGTH**: Number of padding octets (`>= 0`). Note that even a zero-length Padding option adds **4 octets** (2-octet code + 2-octet length) to the DNS message.
- **PADDING Octet Values**: Senders SHOULD fill padding octets with `0x00`, while receivers MUST accept padding octets of any byte value without failing validation.
- **TLS Compression Warning**: Deployments SHOULD disable TLS-level compression (RFC 7525) so zero-filled padding is not compressed away before encryption, which would defeat length hiding.

## 2. Padding Policies Evaluation (RFC 8467)

RFC 7830 intentionally omits padding-length selection. RFC 8467 (October 2018; Mayrhofer, Experimental) evaluates concrete padding strategies and recommends **Block-Length Padding**:

| Strategy                                 | Mechanism                                                                                                         | RFC 8467 Assessment                                                                                                                                 |
| ---------------------------------------- | ----------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Block-Length Padding**                 | Pad messages to the next multiple of a fixed block size (e.g., 128 octets for queries, 468 octets for responses). | **RECOMMENDED**: Strongly collapses message-size cardinality with modest bandwidth overhead; keep block size below path MTU to avoid fragmentation. |
| **Maximal-Length Padding**               | Pad every message to the maximum negotiated protocol message size.                                                | **NOT RECOMMENDED**: Maximizes size confidentiality but incurs prohibitive bandwidth and buffer cost.                                               |
| **Random-Length / Random-Block Padding** | Add random padding bytes or randomize block multiples.                                                            | Higher implementation complexity; requires empirical analysis and may still leak length bounds over repeated queries.                               |
| **No Padding / Fixed-Length Padding**    | Omit padding or add a constant number of bytes to every packet.                                                   | **Not sensible** (Appendix A): Fixed-length padding shifts all sizes by a constant offset and leaks exact original lengths.                         |

## 3. Operational and Security Considerations

- **Encrypted Transport Only**: Padding provides traffic-analysis mitigation only when paired with encrypted transport (DoT, DoH, DoQ); adding padding over cleartext UDP/TCP wastes bandwidth and risks fragmentation without hiding query content.
- **Covert Channel Awareness**: Because RFC 7830 requires receivers to accept arbitrary non-zero padding bytes, security monitors should note that non-zero padding payloads could be abused as a covert channel on untrusted links.
- **DNSSEC Size Shifts**: RFC 8467 notes that wider adoption of DNSSEC-validating clients alters response-size distributions, so operators should periodically review block-length parameters against empirical packet-size telemetry.
  | Strategy | Mechanism | RFC 8467 Assessment |
  | --- | --- | --- |
  | **Block-Length Padding** | Pad messages to the next multiple of a fixed block size (e.g., 128 octets for queries, 468 octets for responses). | **RECOMMENDED**: Strongly collapses message-size cardinality with modest bandwidth overhead; keep block size below path MTU to avoid fragmentation. |
  | **Maximal-Length Padding** | Pad every message to the maximum negotiated protocol message size. | **NOT RECOMMENDED**: Maximizes size confidentiality but incurs prohibitive bandwidth and buffer cost. |
  | **Random-Length / Random-Block Padding** | Add random padding bytes or randomize block multiples. | Higher implementation complexity; requires empirical analysis and may still leak length bounds over repeated queries. |
  | **No Padding / Fixed-Length Padding** | Omit padding or add a constant number of bytes to every packet. | **Not sensible** (Appendix A): Fixed-length padding shifts all sizes by a constant offset and leaks exact original lengths. |
