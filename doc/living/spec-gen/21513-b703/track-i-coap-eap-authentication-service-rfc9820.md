# Track I (I928-I930): CoAP-EAP Authentication Service (RFC 9820)

- **Batch**: `21513-b703` (`offset-producer-seat`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Source**: [RFC 9820](https://www.rfc-editor.org/info/rfc9820/) -- _Authentication Service Based on the Extensible Authentication Protocol (EAP) for Use with the Constrained Application Protocol (CoAP)_ (Proposed Standard, September 2025, IETF ACE WG; R. Marin-Lopez, D. Garcia-Carrillo; DOI `10.17487/RFC9820`)

## 1. Scope and IANA Registrations (I928)

RFC 9820 defines CoAP-EAP, an EAP lower layer that transports EAP messages over CoAP to authenticate a constrained IoT device (EAP peer) to a controller (EAP authenticator) and bootstrap an OSCORE (or DTLS) security association.

| Registry / Parameter     | Value                   | Normative Role                                        |
| ------------------------ | ----------------------- | ----------------------------------------------------- |
| IANA EAP Lower Layer ID  | `10`                    | Identifies CoAP-EAP in EAP lower-layer telemetry      |
| Well-Known Discovery URI | `/.well-known/coap-eap` | Trigger endpoint for Step 0 initiation                |
| Media Type               | `application/coap-eap`  | CBOR-encoded `CoAP-EAP_Info` payload                  |
| CoAP Content-Format      | `269`                   | Wire Content-Format option for `application/coap-eap` |
| Resource Type (`rt`)     | `core.coap-eap`         | CoRE Link Format discovery attribute                  |
| AAA `Framed-MTU`         | `1024` octets           | Maximum EAP packet size across RADIUS/Diameter        |

### Key-Exporting EAP Requirement

- CoAP-EAP **MUST** use a key-exporting EAP method compliant with RFC 5247 that derives a Master Session Key (`MSK >= 64` octets) and Extended Master Session Key (`EMSK >= 64` octets).
- Non-key-exporting EAP methods are prohibited because downstream OSCORE material depends directly on the exported `MSK`.

## 2. Role-Reversal State Machine and HATEOAS Flow (I929)

To support constrained peers that cannot sustain unsolicited CoAP server discovery from the network while keeping the authenticator in control of EAP lock-step retries, CoAP-EAP reverses CoAP roles immediately after Step 0:

1. **Step 0 (Trigger)**: The EAP peer acts as a CoAP client and sends `POST /.well-known/coap-eap` carrying the `No-Response` option (RFC 7967) and an initial relative URI payload (for example, `/a/eap/1`). If a stale trigger targets an invalid path later, the server responds with `4.04 Not Found`.
2. **Steps 1-6 (EAP Exchange)**: Roles reverse -- the EAP authenticator acts as the CoAP client (`POST`) and the EAP peer acts as the CoAP server. Each valid step returns `2.01 Created` with a fresh `Location-Path` URI (HATEOAS state advancement) and deletes the previous step resource to prevent replay and stale-state branching.
3. **Step 7 (Alternate Success and Key Confirmation)**: Once EAP succeeds and the authenticator obtains `MSK`, it derives OSCORE keys and sends an **OSCORE-protected `POST`** carrying the EAP Success packet and `CoAP-EAP_Info`. This serves simultaneously as the RFC 3748 alternate success indication and explicit key confirmation.
4. **Step 8 (Completion)**: The peer verifies OSCORE decryption/authentication, confirms key derivation, and replies with an **OSCORE-protected `2.04 Changed`**.
5. **Failure and Teardown**:
   - EAP Failure is conveyed via an unprotected `4.01 Unauthorized` response.
   - Explicit session teardown uses an OSCORE-protected `DELETE /a/eap/(n)` returning `2.02 Deleted`.
   - Non-responsive peer/authenticator timeout bounds follow CoAP `EXCHANGE_LIFETIME`.

## 3. CBOR Payload, Cipher Suites, and OSCORE Key Derivation (I930)

### CBOR `CoAP-EAP_Info` Map

| CBOR Key      | Field Name         | Semantics                                                       |
| ------------- | ------------------ | --------------------------------------------------------------- |
| `1`           | `Cipher Suite`     | List of offered suites (authenticator) or selected suite (peer) |
| `2`           | `RID-C`            | Recipient ID chosen by the controller/authenticator             |
| `3`           | `RID-I`            | Recipient ID chosen by the IoT device/peer                      |
| `4`           | `Session-Lifetime` | Session lifetime in seconds (default 8 hours per RFC 5247)      |
| `65001-65535` | Experimental       | Reserved for private/experimental extensions                    |

### Registered Cipher Suites

| ID    | AEAD / Hash Algorithm                      | Notes                                    |
| ----- | ------------------------------------------ | ---------------------------------------- |
| `0`   | `AES-CCM-16-64-128` / `SHA-256`            | Default, Mandatory-to-Implement (MTI)    |
| `1`   | `A128GCM` / `SHA-256`                      | OSCORE AEAD suite                        |
| `2`   | `A256GCM` / `SHA-384`                      | OSCORE AEAD suite                        |
| `3`   | `ChaCha20/Poly1305` / `SHA-256`            | OSCORE AEAD suite                        |
| `4`   | `ChaCha20/Poly1305` / `SHAKE256`           | OSCORE AEAD suite                        |
| `5-7` | `TLS_SHA256` / `TLS_SHA384` / `TLS_SHA512` | Appendix A `DTLS_PSK` integration suites |

### OSCORE Key Derivation and Security Controls

- Using HKDF-Expand over the EAP `MSK`, both endpoints bind the negotiated cipher-suite transcript `CS = CS-C || CS-I` directly into the info string to detect downgrade attacks:
  - `Master Secret = KDF(MSK, CS | "COAP-EAP OSCORE MASTER SECRET", length)`
  - `Master Salt = KDF(MSK, CS | "COAP-EAP OSCORE MASTER SALT", length)`
- **DoS Mitigation**: Because Step 0 (`POST /.well-known/coap-eap` with `No-Response`) is unauthenticated and triggers state creation on the authenticator, authenticators **MUST** rate-limit Step 0 triggers and bound concurrent half-open CoAP-EAP contexts.

## 4. Verification Checklist

- [ ] Verify Content-Format `269` (`application/coap-eap`) CBOR encode/decode for keys `1..4`.
- [ ] Verify role reversal from Step 0 (`No-Response`) to Steps 1-8 (`2.01 Created` + `Location-Path` deletion).
- [ ] Verify HKDF-Expand binds `CS = CS-C || CS-I` and fails Step 7 OSCORE validation on any tampered cipher-suite offer.
- [ ] Verify `4.01 Unauthorized` on EAP Failure, `4.04 Not Found` on stale resources, and OSCORE-protected `DELETE` -> `2.02 Deleted`.
