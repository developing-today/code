# Research Supplement: RFC 9614 -- Partitioning as an Architecture for Privacy

- Batch: 21513-b658 (offset-producer-seat)
- Track / Matrix Cells: Track A (A871-A873)
- Workstream: Refs #21513, Refs #18437, Refs #20785
- Primary Source: IETF / IAB RFC 9614 (Informational), "Partitioning as an Architecture for Privacy" (M. Kuhlewind, T. Pauly, C. A. Wood, July 2024) -- https://www.rfc-editor.org/info/rfc9614/

## 1. Executive Summary

RFC 9614 formalizes the architectural principle of **privacy partitioning** -- selectively spreading protocol data, metadata, and transport connections across multiple independent contexts and parties so no single entity can link _who a user is_ (identity/IP/address) with _what the user does_ (application content or target).

## 2. Context Separation Patterns & Threat Boundaries

1. **Cooperating vs. Unaware Servers**:
   - **CONNECT-style Proxying (e.g., MASQUE)**: Works with servers unaware of privacy contexts, requiring additional intermediaries to maintain strong separation.
   - **Oblivious HTTP (OHTTP, RFC 9458)**: Assumes cooperating servers and uses both encryption and connection separation across three distinct contexts:
     - _Client-to-Target context_: Inner HTTP messages encrypted end-to-end between Client and Gateway (visible to Client, Gateway, Target).
     - _Client-to-Gateway context_: Encrypted messages visible to the Relay, which cannot decrypt them.
     - _Transport contexts_: Separate Client-to-Relay and Relay-to-Gateway TCP/TLS connections; multiplexing many Clients over a single Relay-to-Gateway connection expands the anonymity set by sharing the Relay's pseudonym.
2. **Interactive vs. Unidirectional Flows**:
   - Unidirectional telemetry (e.g., PPM metrics collection) can run even after clients disconnect; Privacy Pass can be interactive or non-interactive depending on token caching; CONNECT proxying and OHTTP require bidirectional interactive exchange.
3. **Methodology & Correlation Limits (Section 4)**:
   - Applying privacy partitioning requires (a) enumerating all user-identifying or correlatable metadata exposed by a protocol, and (b) partitioning data so each context receives strictly the minimum necessary information.
   - Partitioning degrades if multiple roles are operated by the same entity unless connection timing is uncorrelated and clients vary identifiers (such as IP addresses) across contexts.

## 3. Application to developing-today/code

- Directly shapes hosted-relay and federation architecture in `developing-today/code`: audit `hosted-worker` and `id-sync` relay boundaries to verify that transport-layer client identifiers (IP, session token) are partitioned from inner encrypted document/sync payloads, and avoid single-operator correlation across relay and target hops.
