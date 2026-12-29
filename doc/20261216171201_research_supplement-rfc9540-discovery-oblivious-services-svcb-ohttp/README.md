# Research Supplement: RFC 9540 -- Discovery of Oblivious Services via Service Binding Records

- **Track / Cells**: Track E (`E343`-`E345`)
- **Batch**: `21513-b260`
- **Issue Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Additive docs-only research supplement (`compiled_by_producer: false`)

## 1. Executive Summary

RFC 9540 (IETF Proposed Standard, published February 2024; authors T. Pauly and T. Reddy) defines how clients dynamically discover that an HTTP or DNS-over-HTTPS (DoH) service supports **Oblivious HTTP (OHTTP, RFC 9458)** using DNS Service Binding (`SVCB` and `HTTPS`) resource records. Rather than relying solely on out-of-band bespoke configuration, services advertise OHTTP support via the `ohttp` SvcParam and expose their gateway and HPKE key configuration through a standardized well-known URI (`/.well-known/ohttp-gateway`).

## 2. Discovery Flow and Wire Conventions

1. **SVCB / HTTPS `ohttp` Parameter (Section 4)**:
   - A target service includes the `ohttp` SvcParam (a valueless flag parameter) in its `SVCB` or `HTTPS` DNS resource record.
   - RFC 9540 defines the interpretation for both the `https` scheme (RFC 9460) and the `dns` scheme (DDR/DNR designated resolver discovery).
   - Presence of `ohttp` signals that the target service has an associated Oblivious Gateway Resource co-located on the same host.
2. **Well-Known Gateway URI (`/.well-known/ohttp-gateway`, Section 5)**:
   - Clients derive the Oblivious Gateway Resource URI using the well-known URI suffix `ohttp-gateway` on the target host.
   - Because discovery binds the gateway to the target's well-known path, the Gateway Resource and Target Resource must reside on the same host (or be fronted by a redirect).
   - Relays forwarding to dynamically discovered gateways MUST use the well-known Gateway Resource and follow HTTP redirects independently of any redirects seen by clients (and may cache those redirects across clients to reduce latency).
3. **Key Configuration Retrieval (Section 6)**:
   - Clients fetch the gateway's HPKE key configuration (`application/ohttp-keys`) from the discovered gateway configuration path.
   - **Relay Discovery Out of Scope**: RFC 9540 assumes the client is already configured with a trusted Oblivious Relay Resource that either provides generic gateway forwarding or a check interface for allowed gateways.

## 3. Applicability Models and Privacy Considerations

- **Upgrading Non-Oblivious HTTP**: A client intending to contact a target prefers OHTTP if the target's `HTTPS` RR advertises `ohttp`.
- **Discovering Alternative Oblivious Services**: A client with a default oblivious DNS resolver can discover network-designated oblivious DoH resolvers via DDR/DNR.
- **Anti-Targeting Risks**:
  - **Key Targeting**: Serving distinct `application/ohttp-keys` configurations to individual clients breaks anonymity sets; key retrieval should avoid client-linkable channels or use consistency checks.
  - **`dohpath` Targeting**: For oblivious DoH servers, unique `dohpath` templates per client can deanonymize users just like unique keys; clients SHOULD mitigate such targeting.

## 4. Verification Commands (For Integrator / Landing Side)

- Confirm file presence and ASCII/Markdown cleanliness:
  - `git status --short`
  - `python3 -c "import pathlib; t=pathlib.Path('doc/20261216171201_research_supplement-rfc9540-discovery-oblivious-services-svcb-ohttp/README.md').read_text(); assert t.isascii()"`

## 5. Primary Sources

- RFC 9540: Discovery of Oblivious Services via Service Binding Records (`https://www.rfc-editor.org/info/rfc9540/`)
- IETF Datatracker (`draft-ietf-ohai-svcb-config-03`): `https://datatracker.ietf.org/doc/html/draft-ietf-ohai-svcb-config-03`
