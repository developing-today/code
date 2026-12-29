# RFC 9458: Oblivious HTTP (OHTTP)

- **Batch**: `21513-b224` (`offset-producer-seat`, Track E `E295`-`E297`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Source**: M. Thomson and C. A. Wood, IETF RFC 9458 (January 2024), _Oblivious HTTP_ (`https://www.rfc-editor.org/info/rfc9458/`)

## 1. Architecture and Non-Collusion Trust Model

Oblivious HTTP (OHTTP) lets a **Client** send HTTP requests to a **Target Resource** without allowing the target to correlate requests with the client's network identity (IP address) or link independent requests from the same client. It splits visibility across four roles:

1. **Client**: Serializes the inner HTTP request as Binary HTTP (RFC 9292 `message/bhttp`), encrypts it with HPKE (RFC 9180 Base Mode) under the gateway's public key, and sends an outer HTTPS `POST` to the relay.
2. **Oblivious Relay Resource (Relay)**: Sees the client's IP address and outer transport headers (`Host`, `User-Agent`, `Content-Length`), forwards the opaque encrypted body to a **single** paired gateway over HTTPS, and MUST NOT forward client-identifying headers (`Via`, `Forwarded`, source IP).
3. **Oblivious Gateway Resource (Gateway)**: Decrypts the HPKE-encapsulated request, forwards or fulfills the inner HTTP request against the Target Resource, encrypts the response using keys derived from the same HPKE context (requiring no extra round trip), and returns it to the relay.
4. **Target Resource**: Processes ordinary HTTP semantics and may be co-located with the Gateway.

**Critical Trust Boundary**: The Relay and Gateway MUST be operated by independent, non-colluding entities. If one entity operates or joins logs across both, client unlinkability collapses completely.

## 2. Media Types and Encapsulation Format

RFC 9458 registers three media types:

- **`application/ohttp-keys`**: Authenticated, integrity-protected HPKE key configuration for the Gateway (1-byte Key ID + 2-byte KEM ID + 2-byte KDF ID + 2-byte AEAD ID + public key).
- **`message/ohttp-req`**: Outer `POST` body carrying the 7-byte header + HPKE encapsulated key + AEAD ciphertext of the inner `message/bhttp` request (`info` label `"message/bhttp request�" || hdr`).
- **`message/ohttp-res`**: Outer response body carrying the response nonce and AEAD ciphertext of the inner `message/bhttp` response.

If the Gateway does not recognize the Key ID or cipher suite, it may respond with HTTP `422 (Unprocessable Content)`.

## 3. Replay, Key Consistency, and Traffic Analysis

- **Anti-replay**: HPKE Base Mode does not prevent replays by itself. Gateways and applications must reject replayed requests (e.g., via request-level anti-replay caches and inner `Date` headers) or guarantee idempotent handling.
- **Key consistency**: All clients must share the same widely distributed key configuration; handing unique keys to small cohorts enables partitioning/tracking attacks.
- **Padding**: Because outer ciphertext length leaks inner payload size to the Relay, clients and gateways should apply Binary HTTP zero-byte padding (RFC 9292) inside the encrypted envelope.
