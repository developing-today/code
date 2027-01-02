# Keyfactor EJBCA (`9.3` → `9.9` & `Community 9.6`, 2025–2026): Composite ML-DSA & Chimera PQC Certificates, WildFly 39 Architecture & Community-vs-Enterprise Trade-Offs vs. OpenBao PKI, `cert-manager` & `step-ca`

- **Catalog lane**: Databases, AuthZ & Infra (Lane 4)
- **Batch**: `research-library-lane4-b205-v1`
- **Status**: `r2` deep-dive reference (verified against Keyfactor EJBCA `9.3`–`9.9` / `Community 9.6` release notes and PKI comparisons as of December 2026)
- **Scope**: **Keyfactor EJBCA (`9.3`–`9.9` & `EJBCA Community 9.6`, 2025–2026)** — IETF Composite ML-DSA (`ML-DSA-44`/`65`/`87` + classical), Chimera PQC certificates, WildFly 39 + Bouncy Castle `1.83` runtime, DB-migrated `cesecore`/`ocsp` config, and Community-vs-Enterprise licensing boundaries — contrasted against [OpenBao `2.4`–`2.7.3`](./openbao-24-to-273-2025-2026-declarative-self-init-namespaces-cel-policies-postgres-ha-and-valkey-plugin-2026.md), [`cert-manager v1.18`–`v1.22` & `csi-driver-spiffe`](./cert-manager-v118-to-v122-2025-2026-p384-default-ari-mldsa-roadmap-csi-driver-spiffe-and-rfc8813-key-usages-2026.md), and [Infisical `0.167` PKI](./infisical-0167-2025-2026-self-hosted-secrets-manager-mit-vs-homelab-ee-pki-acme-scep-est-dynamic-secrets-and-vs-openbao-vault-sops-for-fleet-talos-and-homelab-2026.md) for **`fleet`**, **Talos Linux**, and **homelab**.

---

## 1. Executive Summary & Architectural Verdict

**Keyfactor EJBCA** is the long-standing Java/Jakarta EE enterprise Certificate Authority (CA), Registration Authority (RA), and OCSP Responder platform. Across 2025–2026, EJBCA progressed from **`9.2`** (Jan 2025) through **`9.5`** (Feb 2026), **`9.6` / `Community 9.6`** (May 2026), up to **`9.9`** (late 2026), cementing its lead in **post-quantum X.509 issuance** by shipping **IETF Composite ML-DSA (`ML-DSA-44`/`65`/`87` paired with RSA/ECDSA/EdDSA)** on **WildFly 39** + **Bouncy Castle `1.83`** ([EJBCA 9.5 Release Notes](https://docs.keyfactor.com/ejbca/latest/ejbca-9-5-release-notes); [EJBCA Release Notes Summary](https://docs.keyfactor.com/ejbca/latest/ejbca-release-notes-summary); [EJBCA Change Log](https://docs.keyfactor.com/ejbca/latest/ejbca-change-log-summary)).

However, for **`fleet`**, **Talos Linux**, **`Launchpad`**, and **homelab** infrastructure:

1. **Do NOT deploy EJBCA for internal Kubernetes/homelab PKI**: Operating WildFly 39 + JVM + relational DB + `ConfigDump` is vastly heavier than **`cert-manager v1.22` + `csi-driver-spiffe`** (in-cluster workload identity), **OpenBao `2.7` PKI** (unified secrets + PKI), or **Smallstep `step-ca >= 0.30.0`** (single-binary Go private ACME + SSH CA).
2. **Watch the Community-vs-Enterprise cadence gap**: `EJBCA Community` ships only at periodic checkpoints (`9.0`, `9.1`, `9.3`, `9.6`) behind Enterprise (`9.9`), and Keyfactor explicitly positions Community Edition as non-production/evaluation-oriented ([Infisical PKI Comparison, Oct 2026](https://infisical.com/llms-full.txt)).
3. **Use EJBCA strictly as a PQC / compliance reference (or enterprise root CA)**: If an external regulated workload ever requires WebTrust/eIDAS auditability, dedicated OCSP responders, or **IETF Composite ML-DSA / Chimera PQC X.509 certificates** before lightweight CAs finalize PQC support, EJBCA `9.5+` is the benchmark implementation.

---

## 2. EJBCA `9.5`–`9.9` Technical Highlights & Architecture

- **Composite ML-DSA & Chimera PQC Terminology (`9.5`, Feb 2026)**:
  - Issues X.509 certificates with **Composite keys** combining one classical algorithm (`RSA`, `ECDSA`, or `EdDSA`) with one NIST PQC algorithm (`ML-DSA-44`, `ML-DSA-65`, or `ML-DSA-87`) aligned with IETF Composite ML-DSA draft v13/v15 (note: **Key Recovery is not supported** for composite keys in `9.5`) ([EJBCA 9.5 Release Notes](https://docs.keyfactor.com/ejbca/latest/ejbca-9-5-release-notes)).
  - Renamed legacy EJBCA "Hybrid" certificates to **Chimera certificates** to distinguish dual-extension hybrid certs from single-key Composite certs.
- **Runtime & Database State Migration**:
  - Upgraded to **WildFly 39** and **Bouncy Castle `1.83`**, added Auth0 as a built-in OIDC provider, and expanded Container Set HSM support.
  - Migrated static file properties (`cesecore.properties` CRL fetch/character rules and `ocsp.properties` `warningTimeBeforeExpiration`) into the database for UI and `ConfigDump` management—improving dynamic ops while increasing DB coupling.

---

## 3. Comparison Matrix: EJBCA (`9.6`/`9.9`) vs. OpenBao PKI, `cert-manager` & `step-ca`

| Dimension                             | Keyfactor EJBCA (`9.6` CE / `9.9` EE)         | OpenBao (`2.7.x`) PKI                                                                                                                                              | `cert-manager v1.22` + `csi-driver-spiffe`                                                                                                                       | Smallstep `step-ca` (`>= 0.30.0`)           |
| :------------------------------------ | :-------------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------ |
| **Runtime Footprint**                 | **Heavy** (WildFly 39 JVM + SQL DB)           | Medium (Go binary + Raft/PG)                                                                                                                                       | Light (K8s controllers)                                                                                                                                          | **Lightest** (single Go binary + PG/Badger) |
| **PQC X.509 Maturity (2026)**         | **Leading** (Composite ML-DSA + Chimera)      | Roadmap / classical                                                                                                                                                | ML-DSA roadmap; P-384 default ([sibling](./cert-manager-v118-to-v122-2025-2026-p384-default-ari-mldsa-roadmap-csi-driver-spiffe-and-rfc8813-key-usages-2026.md)) | Classical X.509 + SSH CA                    |
| **OSS / Production Licensing**        | CE trails EE; framed as non-prod              | **100% MPL-2.0** OSS                                                                                                                                               | **100% Apache-2.0** CNCF                                                                                                                                         | **100% Apache-2.0** OSS                     |
| **SSH CA Support**                    | No (X.509-focused)                            | Yes (SSH secrets engine)                                                                                                                                           | No                                                                                                                                                               | **First-class** (OIDC → SSH certs)          |
| **Fit for `fleet` / Talos / Homelab** | **Avoid** unless regulated/PQC root CA needed | **Best** if already running OpenBao ([sibling](./openbao-24-to-273-2025-2026-declarative-self-init-namespaces-cel-policies-postgres-ha-and-valkey-plugin-2026.md)) | **Default** for Talos K8s workloads                                                                                                                              | **Best** standalone private ACME + SSH CA   |

---

## 4. Sources & References

1. [Keyfactor Docs — EJBCA `9.5` Release Notes (Feb 2026)](https://docs.keyfactor.com/ejbca/latest/ejbca-9-5-release-notes) — Verified Composite ML-DSA (`44`/`65`/`87` + classical, IETF draft v13/v15), Chimera rename, WildFly 39, Bouncy Castle `1.83`, Auth0 OIDC, and DB property migrations.
2. [Keyfactor Docs — EJBCA Release Notes Summary (`9.0`–`9.9` & Community Checkpoints)](https://docs.keyfactor.com/ejbca/latest/ejbca-release-notes-summary) — Verified `9.9` Enterprise progression vs. `Community 9.3` / `9.6` checkpoints.
3. [Keyfactor Docs — EJBCA Change Log Summary](https://docs.keyfactor.com/ejbca/latest/ejbca-change-log-summary) — Verified `9.2` (Jan 2025) and `9.6` (May 2026) release cadence.
4. [Infisical Documentation (`llms-full.txt`, Oct 2026)](https://infisical.com/llms-full.txt) — Verified Keyfactor's non-production positioning of EJBCA Community Edition.

### Related Sibling Catalog References

- [OpenBao `2.4`–`2.7.3` (2025–2026): Declarative Self-Init, Namespaces, CEL Policies & PostgreSQL HA](./openbao-24-to-273-2025-2026-declarative-self-init-namespaces-cel-policies-postgres-ha-and-valkey-plugin-2026.md)
- [`cert-manager v1.18`–`v1.22` (2025–2026): P-384 Default, ARI, ML-DSA Roadmap & `csi-driver-spiffe`](./cert-manager-v118-to-v122-2025-2026-p384-default-ari-mldsa-roadmap-csi-driver-spiffe-and-rfc8813-key-usages-2026.md)
- [Infisical `0.167` (2025–2026): Self-Hosted Secrets Manager & PKI vs. OpenBao, Vault & SOPS](./infisical-0167-2025-2026-self-hosted-secrets-manager-mit-vs-homelab-ee-pki-acme-scep-est-dynamic-secrets-and-vs-openbao-vault-sops-for-fleet-talos-and-homelab-2026.md)
