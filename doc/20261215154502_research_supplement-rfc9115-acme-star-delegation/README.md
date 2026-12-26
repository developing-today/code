# RFC 9115: ACME Profile for Generating Delegated Certificates (STAR Delegation)

- **Story / Programme**: `developing-today/code#21513` (Refs `#18437`, `#20785`)
- **Batch / Track**: `21513-b212` / Track B (`B280`-`B282`)
- **Primary Reference**: Y. Sheffer, D. Lopez, O. Gonzalez de Dios, A. Pastor Perales, T. Fossati, _An ACME Profile for Generating Delegated Certificates_, IETF RFC 9115, Proposed Standard, September 2021 (`https://www.rfc-editor.org/info/rfc9115/`).

## 1. Purpose and Roles

RFC 9115 builds on ACME (RFC 8555) and Short-Term, Automatically Renewed (STAR) certificates (RFC 8739) to let an **Identifier Owner (IdO)** -- such as a content provider owning a domain -- delegate TLS certificate issuance to a **Name Delegation Consumer (NDC)** -- such as a CDN -- **without sharing private cryptographic keys** and without requiring changes to deployed TLS clients or servers. Because certificates are short-lived and renewed automatically by the CA, the IdO can terminate delegation cleanly by cancelling the STAR order at the CA rather than relying on fragile revocation lists.

## 2. Two-Order Delegation Flow (`Order1` and `Order2`)

1. **NDC -> IdO (`Order1`)**: The NDC generates its own asymmetric key pair and CSR, then submits an ACME order (`Order1`) to the IdO's ACME proxy endpoint.
2. **IdO Order Creation**: The IdO creates `Order1` directly in the `ready` state with a zero-element `authorizations` array (since the IdO owns the identifier and performs domain validation with the CA), populated with the delegation and `auto-renewal` settings. `Order1` MUST NOT include top-level `notBefore` or `notAfter` attributes.
3. **IdO -> CA (`Order2`)**: The IdO submits a corresponding ACME STAR order (`Order2`) to the CA, proves identifier control, and finalizes `Order2` using the NDC's CSR.
4. **State Propagation**: Once `Order2` succeeds at the CA, the IdO copies the `star-certificate` URL from `Order2` into `Order1` and transitions `Order1` to `valid`. If `Order2` fails, the IdO transitions `Order1` to `invalid`.

## 3. Certificate Retrieval and Proxy Rewriting Rules

- **Retrieval and Reload Timers**: The NDC polls and fetches the active short-term certificate from the `star-certificate` URL (which may allow unauthenticated HTTP GET when configured per RFC 8739). The NDC uses the `Cert-Not-Before` and `Cert-Not-After` HTTP response headers returned by the CA to schedule automated certificate reloads before expiry.
- **Strict Proxy Field Rewriting**: When the IdO proxies ACME responses between the CA and the NDC:
  - **MUST rewrite** to point at the IdO proxy: `finalize` URL, `Location` header, and `Link` headers.
  - **Copy as-is** from `Order2` to `Order1`: `status`, `expires`, `authorizations`, `identifiers`, `auto-renewal`, and `star-certificate`.

## 4. Security and Spec-Gen Implications

- **Zero Key Material Sharing**: Private keys remain strictly inside the NDC's security boundary while domain authority remains strictly with the IdO.
- **State Machine Invariants**: Specifications modeling delegated ACME workflows should explicitly enforce the `Order1`/`Order2` state mapping (`ready` -> `valid` | `invalid`), forbid `notBefore`/`notAfter` on `Order1`, and verify proxy URL rewriting rules so NDC clients never bypass the IdO control plane prematurely.
- **Primary Reference**: Y. Sheffer, D. Lopez, O. Gonzalez de Dios, A. Pastor Perales, T. Fossati, _An ACME Profile for Generating Delegated Certificates_, IETF RFC 9115, Proposed Standard, September 2021 (`https://www.rfc-editor.org/info/rfc9115/`).
