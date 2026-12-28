# Track B Supplement (B67-B69): X.509 Certificate Revocation -- OCSP Retirement, CRLs & Short-Lived Certificates

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track B (Auth, Identity, Cryptography & Access Control) -- `B67`, `B68`, `B69`
- **Created**: 2026-12-12T07:09:30Z

## 1. Scope & Motivation

Web PKI certificate revocation has shifted decisively away from real-time Online
Certificate Status Protocol (OCSP) lookups toward Certificate Revocation Lists
(CRLs) consumed by browser summarization pipelines (e.g., CRLite) and short-lived
subscriber certificates. Legacy ACME clients, reverse proxies, and non-browser
TLS clients that still request OCSP Must-Staple or require OCSP responder URLs
now fail renewal or handshake checks.

## 2. OCSP Retirement vs. CRLs & Short-Lived Certificates (`B67`)

| Mechanism                                                   | Operational Model                                                     | Current Web PKI Direction                                                                                                                                     |
| ----------------------------------------------------------- | --------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **OCSP / OCSP Must-Staple**                                 | Real-time responder lookup or server-stapled signed status            | **Retired at Let's Encrypt (2025)**: OCSP Must-Staple rejected (May 7, 2025), OCSP URLs dropped from certificates, OCSP responders shut down (August 6, 2025) |
| **CRLs (CRL Distribution Points)**                          | Periodic CA-published revocation lists aggregated by browsers/clients | Primary revocation publication channel for standard certificates; avoids per-visit privacy leakage to CA responders                                           |
| **Short-Lived Certificates (< 7 days, e.g. 6-day profile)** | Validity window short enough that expiry bounds exposure              | Increasingly preferred for automated ACME workloads; eliminates revocation-check latency once root-program rules align                                        |

Primary references:

- Let's Encrypt -- Ending OCSP Support in 2025: https://letsencrypt.org/2024/12/05/ending-ocsp
- Let's Encrypt Community -- Short-Lived Profile Revocation & Root Program Rules: https://community.letsencrypt.org/t/shortlived-profile-certificate-revocation/244178

## 3. Non-Browser Client & Proxy Failure Modes (`B68`)

- **ACME Must-Staple Renewal Failures**: ACME clients requesting the TLS Feature
  (`status_request` / OCSP Must-Staple) extension receive `403 unauthorized`
  errors from CAs that retired OCSP.
- **Strict OCSP-Only TLS Clients**: VPNs, mTLS gateways, and custom TLS
  verifiers configured to require an AIA OCSP URI will reject valid CRL-only
  certificates unless updated to tolerate absent OCSP extensions or consume CRLs.
- **Short-Lived Renewal Cadence**: Adopting 6-day certificates (or preparing for
  shorter industry maximum lifetimes) breaks weekly cron jobs and slow manual
  DNS propagation; automated ACME renewal with ARI/early-window triggers is
  mandatory.

## 4. PKI & TLS Operations Guidelines for ID (`B69`)

1. **Remove OCSP Must-Staple & Mandatory OCSP Stapling Checks**: Audit ACME
   client profiles, Nginx/Envoy/Caddy configs, and non-browser TLS verifiers so
   no workflow fails when certificates omit OCSP URLs.
2. **Automate Frequent ACME Renewals with Fast DNS/HTTP Challenges**: Run
   renewal checks at least twice daily with jitter so shorter certificate
   lifetimes renew well before expiry even across transient CA outages.
3. **Prefer Short-Lived Credentials for Internal mTLS**: For internal service-to-
   service identities, pair short certificate TTLs (hours to days) with automated
   rotation rather than operating high-availability internal OCSP responders.
   | Mechanism | Operational Model | Current Web PKI Direction |
   | --- | --- | --- |
   | **OCSP / OCSP Must-Staple** | Real-time responder lookup or server-stapled signed status | **Retired at Let's Encrypt (2025)**: OCSP Must-Staple rejected (May 7, 2025), OCSP URLs dropped from certificates, OCSP responders shut down (August 6, 2025) |
   | **CRLs (CRL Distribution Points)** | Periodic CA-published revocation lists aggregated by browsers/clients | Primary revocation publication channel for standard certificates; avoids per-visit privacy leakage to CA responders |
   | **Short-Lived Certificates (< 7 days, e.g. 6-day profile)** | Validity window short enough that expiry bounds exposure | Increasingly preferred for automated ACME workloads; eliminates revocation-check latency once root-program rules align |
