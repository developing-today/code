# IETF RFC 8915: Network Time Security for the Network Time Protocol (NTS)

- Track / Matrix Cells: Track F (F856-F858)
- Batch: 21513-b648 (offset-producer-seat)
- References: Refs #21513, Refs #18437, Refs #20785
- Primary Source: https://www.rfc-editor.org/info/rfc8915/ (D. Franke, D. Sibold, K. Teichel, M. Dansarie, R. Sundblad, September 2020)

## Scope and Architecture

RFC 8915 is an IETF Standards Track specification defining Network Time Security (NTS), a cryptographic mechanism that authenticates client-server NTPv4 exchanges without requiring per-client server state during NTP packet processing. NTS splits into two phases:

1. NTS Key Establishment (NTS-KE) over modern TLS.
2. Authenticated NTPv4 packet exchange using AEAD extension fields and opaque server cookies.

## NTS-KE Record Negotiation and Error Handling

- Next Protocol Negotiation (Record Type 1): MUST appear exactly once in every NTS-KE request and response with the Critical Bit set; its body carries 16-bit network-byte-order Protocol IDs from the IANA registry (0 for NTPv4).
- Error codes: `0` (Unrecognized Critical Record; client SHOULD NOT retry unmodified), `1` (Bad Request; malformed or timed-out request; client SHOULD NOT retry unmodified), and `2` (Internal Server Error; client MAY retry).
- Retry backoff: clients SHOULD use exponential backoff with initial/minimum interval 10 seconds, base 1.5, and maximum 5 days (`t = min(10 * 1.5^(n-1), 432000)` seconds).
- Warning records: clients MUST NOT send Warning records; unrecognized warning codes from a server MUST be treated as errors.

## Key Export, Packet Structure, and Stateless Cookies

- TLS exporter (RFC 5705): NTS-KE exports session keys using the disambiguating label `"EXPORTER-network-time-security"` and a five-octet per-association context value starting with two zero octets (NTPv4 Protocol ID) followed by the two-octet Numeric Identifier of the negotiated AEAD algorithm in network byte order.
- Protected NTPv4 packet layout: the standard 48-octet NTP header and unencrypted extension fields are authenticated (not encrypted), followed by an AEAD extension field containing the authentication tag and optional ciphertext.
- Cookies: analogous to TLS session tickets (RFC 5077), cookies carry encrypted client key material using a server master key `K` and non-secret key identifier `I` with a nonce-misuse-resistant AEAD such as `AEAD_AES_SIV_CMAC_256` (RFC 5297).

## Relevance to Security Engineering

- NTS mitigates on-path MITM tampering of NTPv4 timestamps while preserving server scalability through stateless encrypted cookies, though it does not protect against compromised time servers themselves.
