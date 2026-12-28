# Research Supplement: RFC 9677 - CDNI Metadata for Delegated Credentials

- **Batch / Track**: 21513-b670 / Track F (F886-F888)
- **Primary Source**: IETF RFC 9677, _Content Delivery Network Interconnection (CDNI) Metadata for Delegated Credentials_, Proposed Standard, October 2024
- **Authors / Area**: F. Fieau, E. Stephan, G. Bichot, C. Neumann, CDNI Working Group / Web and Internet Transport Area (WIT)
- **Canonical URL**: https://www.rfc-editor.org/info/rfc9677/ (DOI: 10.17487/RFC9677)
- **References**: Refs #21513, Refs #18437, Refs #20785

## 1. Executive Summary

RFC 9677 specifies extensions to the Content Delivery Network Interconnection (CDNI) Footprint & Capabilities Advertisement Interface (FCI, RFC 8008) and Metadata Interface (MI, RFC 8006) to automate HTTPS delivery delegation from an upstream CDN (uCDN) to a downstream CDN (dCDN) using TLS Delegated Credentials (RFC 9345). By advertising dCDN credential capacity via `FCI.DelegatedCredentials` and distributing short-lived credential arrays via `MI.DelegatedCredentials`, RFC 9677 enables secure TLS termination delegation without sharing the uCDN's long-lived certificate private keys.

## 2. Protocol Objects & Delegation Call Flow

### 2.1 Capability Advertisement & Metadata Objects

- **`FCI.DelegatedCredentials`**: Advertised by the dCDN over CDNI FCI (RFC 8008) to declare support for `MI.DelegatedCredentials` and communicate the maximum number of delegated credentials the dCDN can store and serve concurrently.
- **`MI.DelegatedCredentials`**: Served by the uCDN over CDNI MI (RFC 8006), delivering an array of RFC 9345 delegated credentials bound to the dCDN's public keys so the uCDN can provision a right-sized pool in advance or on demand.
- **IANA Registrations**: Registers both the `CDNI MI.DelegatedCredentials` and `CDNI FCI.DelegatedCredentials` payload types.

### 2.2 Six-Step Delegation Lifecycle

1. The uCDN holds a provisioned TLS certificate (acquisition from the Content Service Provider is out of scope).
2. The uCDN generates delegated credentials bound to known dCDN public keys (either pre-generated as a pool or generated on demand once capacity is known).
3. The dCDN advertises `MI.DelegatedCredentials` capability and its maximum supported credential count via `FCI.DelegatedCredentials`.
4. The dCDN retrieves the array of delegated credentials via `MI.DelegatedCredentials`.
5. End-user clients establish TLS connections directly with dCDN endpoints using those RFC 9345 delegated credentials.
6. Prior to expiration, the uCDN rotates and delivers fresh delegated credentials over CDNI MI.

### 2.3 Security & Privacy Considerations

- **Blast-Radius Reduction**: Short-lived delegated credentials bound to dCDN-held keys eliminate transferring the origin/uCDN private key across administrative boundaries.
- **Credential Exfiltration Risk**: RFC 9677 warns that single or systematic unauthorized retrieval of delegated credentials and their paired private keys would let an attacker decrypt end-user traffic (including PII) intended for the origin service, underscoring strict mutual authentication and access control on CDNI MI endpoints.

## 3. Architectural Applicability to developing-today/code

- **Capability-Bounded Credential Rotation (`id-caps`, `hosted-worker`)**: Having downstream relays or edge workers advertise their max active credential slot count before upstream minting prevents pool exhaustion and over-provisioning.
- **Short-Lived Public-Key-Bound Delegation**: Delegating TLS or RPC termination via time-bounded credentials signed by an upstream authority -- never by copying root private keys -- mirrors zero-trust edge deployment patterns.
- **Proactive Pre-Expiry Refresh**: Refreshing credential arrays ahead of expiry over an authenticated metadata control plane prevents client handshake outages during key rollover.

## 4. Verification & Handoff Notes

- Strictly additive documentation supplement; no runtime code, Cargo manifests, or build files modified.
- `compiled_by_producer: false`; integrator should verify clean `git am --3way` application and markdown hygiene.
