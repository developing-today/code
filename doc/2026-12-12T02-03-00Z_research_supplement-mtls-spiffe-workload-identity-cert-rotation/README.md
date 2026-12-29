# Track E Supplement (E49-E51): Mutual TLS, SPIFFE X.509-SVID Workload Identity & Live Certificate Rotation

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track E (Security, Auth, Crypto & Sandboxing) -- `E49`, `E50`, `E51` (backfill from `21513-b40`)
- **Created**: 2026-12-12T02:03:00Z

## 1. Scope & Motivation

Service-to-service communication in distributed deployments often defaults to static
bearer tokens or long-lived self-signed certificates that are painful to rotate and
vulnerable to replay. Mutual TLS (mTLS) backed by SPIFFE X.509-SVIDs binds every
workload's cryptographic identity directly to the TLS handshake and automates
short-lived certificate rotation without process restarts.

## 2. SPIFFE X.509-SVID Model (`E49`)

| Component               | Standard Role                                        | Key Constraint                                                                                   |
| ----------------------- | ---------------------------------------------------- | ------------------------------------------------------------------------------------------------ |
| **Trust Domain**        | Root cryptographic boundary (e.g., prod vs. staging) | Separate trust domains isolate blast radius across environments or regions                       |
| **SPIFFE ID**           | Canonical URI workload identifier                    | Encoded as **exactly one** URI Subject Alternative Name (SAN) in an X.509-SVID                   |
| **Leaf X.509-SVID**     | Short-lived workload authentication certificate      | Only leaf certificates may authenticate callers; preferred over JWT-SVIDs to avoid bearer replay |
| **Signing Certificate** | CA certificate (`cA=true`, `keyCertSign`)            | Used strictly for validation chaining, never for direct workload authentication                  |
| **Trust Bundle**        | JWK set (`use: "x509-svid"`, `x5c` DER CA certs)     | Enables dynamic bundle updates and cross-domain federation                                       |

Primary references:

- SPIFFE X509-SVID specification: https://spiffe.io/docs/latest/spiffe-specs/x509-svid/
- SPIFFE Concepts overview: https://spiffe.io/docs/latest/spiffe-about/spiffe-concepts/
- `spiffe-rustls` crate documentation: https://docs.rs/spiffe-rustls

## 3. Zero-Restart Rotation in Rust (`E50`)

`spiffe-rustls` connects `rustls::ClientConfig` and `rustls::ServerConfig` to a live
`spiffe::X509Source` backed by the SPIFFE Workload API:

- **Automatic Handshake Freshness**: When the local SPIRE agent rotates leaf SVIDs
  or trust bundles, subsequent TLS handshakes automatically pick up the new material
  without restarting the Rust service.
- **URI SAN Identity Matching**: Outbound client verification authenticates the peer's
  SPIFFE ID URI SAN rather than requiring a DNS SAN match, allowing direct loopback
  (`localhost`) or IP connections without fragile hostname hacks.
- **Explicit Authorization**: Default builders (`TrustDomainPolicy::AnyInBundleSet`
  and `authorizer::any`) accept any authenticated workload in the bundle set;
  production deployments should lock down to `TrustDomainPolicy::LocalOnly` (or an
  explicit `AllowList`) paired with `authorizer::exact` or an explicit `Authorizer`.

## 4. Recommendations for ID Service Mesh & Hosted Nodes (`E51`)

1. Prefer **X.509-SVID mTLS** over bearer JWTs for direct backend service-to-service
   links whenever no L7 terminating proxy prevents mTLS pass-through.
2. Isolate staging and production ID clusters into separate trust domains so a
   compromised staging workload cannot authenticate against production services.
3. Enforce explicit peer-identity allowlists (`authorizer::exact` or `AllowList`)
   after cryptographic verification rather than trusting any certificate signed by
   the bundle.
   | Component | Standard Role | Key Constraint |
   | --- | --- | --- |
   | **Trust Domain** | Root cryptographic boundary (e.g., prod vs. staging) | Separate trust domains isolate blast radius across environments or regions |
   | **SPIFFE ID** | Canonical URI workload identifier | Encoded as **exactly one** URI Subject Alternative Name (SAN) in an X.509-SVID |
   | **Leaf X.509-SVID** | Short-lived workload authentication certificate | Only leaf certificates may authenticate callers; preferred over JWT-SVIDs to avoid bearer replay |
   | **Signing Certificate** | CA certificate (`cA=true`, `keyCertSign`) | Used strictly for validation chaining, never for direct workload authentication |
   | **Trust Bundle** | JWK set (`use: "x509-svid"`, `x5c` DER CA certs) | Enables dynamic bundle updates and cross-domain federation |
