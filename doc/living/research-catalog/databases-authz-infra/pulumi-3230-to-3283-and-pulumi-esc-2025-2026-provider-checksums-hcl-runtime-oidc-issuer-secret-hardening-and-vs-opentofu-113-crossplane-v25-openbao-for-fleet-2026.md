# Pulumi (`3.230` – `3.283.0`) & Pulumi ESC (2025–2026): Provider Checksums, `runtime: hcl`, Arbitrary-Audience OIDC, Secret-Leak Hardening, and Trade-Offs vs. OpenTofu `1.13`, Crossplane `v2.5` & OpenBao for `fleet`

- **Catalog Lane**: Research Library Lane 4 — Databases, AuthZ & Infra (`doc/living/research-catalog/databases-authz-infra/`)
- **Tracking Reference**: `Refs #20785`
- **Research Date**: `2026-12-30`
- **Scope**: **Pulumi CLI & Engine `3.230` – `3.283.0`** (Apr – Dec 23, 2026) and **Pulumi ESC** (Environments, Secrets & Configuration); Apache-2.0 CLI/SDKs vs. closed-source Pulumi Cloud/ESC SaaS boundary; provider plugin checksum verification (`#26187`, `#26199`, `#26218`); late-2026 secret-redaction, path-traversal, and DNS-rebinding hardening (`#26248`–`#26251`, `#26193`, `#25834`, `#26198`); **`runtime: hcl`** following HashiCorp's December 2025 archival of CDKTF; July 2026 retirement of standalone `esc` CLI into `pulumi env` and October 2026 arbitrary-audience OIDC issuance; architectural comparison against OpenTofu `1.10`–`1.13.11`, Crossplane `v2.5`, and OpenBao `2.4`–`2.7.3` for `fleet` (GCP, Cloudflare, Talos Linux).

---

## 1. Executive Assessment

**Pulumi** is the leading general-purpose-language Infrastructure-as-Code (IaC) engine (TypeScript, Go, Python, C#, Java, YAML, and now unmodified HCL), paired with **Pulumi ESC** for dynamic OIDC/secrets orchestration. Between late 2025 and December 23, 2026 (`v3.283.0`), Pulumi consolidated its post-CDKTF market position while exposing a sharp **open-source CLI vs. closed-source control-plane** divide that directly governs its fit for `developing-today/code` ([Pulumi CHANGELOG.md](https://github.com/pulumi/pulumi/blob/master/CHANGELOG.md), [Pulumi Releases](https://github.com/pulumi/pulumi/releases), [Pulumi Versions](https://www.pulumi.com/docs/install/versions/)):

1. **Supply-Chain & Secret-Handling Hardening (`3.283.0`, Dec 23, 2026)**: Late-2026 releases added on-demand **provider plugin checksum verification** (`#26199`), stack-state checksum persistence (`#26187`/`#26202`), and experimental `--plugin-checksums` SDK embedding (`#26218`), alongside a broad security sweep patching CLI profiling DNS rebinding (`#26250`), loopback-only `view-trace` binding (`#26284`), stack-name workspace path traversal (`#26248`), secret-archive redaction in diffs (`#26251`), nested secret property-name leaks (`#26193`), and plaintext SDK debug log leaks (`#25834`, `#26198`).
2. **Post-CDKTF Positioning (`runtime: hcl`)**: Following HashiCorp's **December 2025 archival of CDK for Terraform (CDKTF)**, Pulumi added **`runtime: hcl`** to execute unmodified `.tf` files on Pulumi's engine and positioned Pulumi Cloud as a drop-in Terraform/OpenTofu state backend ([Pulumi Terraform Alternatives 2026](https://www.pulumi.com/blog/best-terraform-alternatives/)).
3. **Pulumi ESC Consolidation — Closed-Source SaaS Boundary**: Pulumi retired the standalone `esc` CLI in **July 2026** (folding it into `pulumi env`), added `pulumi env setup` for AWS/Azure/GCP OIDC trust (Sep 2026), and enabled ESC to **sign short-lived OIDC tokens for any audience** (Oct 15, 2026) ([Eliminating CI Secrets with ESC](https://www.pulumi.com/blog/eliminating-ci-secrets-with-pulumi-esc/), [Pulumi ESC vs. Vault 2026](https://faun.dev/toolbox/pulumi-esc-vs-vault/)). **Crucial Caveat**: While the Pulumi CLI/SDKs are **Apache-2.0**, **Pulumi ESC itself is closed-source and hosted-only** inside Pulumi Cloud (free tier capped at **25 secrets** and **10,000 API calls/month**, with paid per-secret-hour + per-10k-call metering and enterprise-gated SAML/audit logs).

**Bottom Line for `developing-today/code`**:

- **Keep `fleet`'s core GCP, Cloudflare, and Talos bootstrap IaC on OpenTofu `1.13.x` + OpenBao (`2.4`–`2.7.3`)** ([OpenTofu 1.10–1.13.11](./opentofu-110-to-11311-2025-2026-client-side-state-encryption-openbao-gcp-kms-aad-oci-registries-ephemeral-values-and-vs-terraform-117-for-fleet-talos-and-cloudflare-2026.md)) and in-cluster continuous reconciliation on **Crossplane `v2.5` / Flux** ([Crossplane v2.5 vs. OpenTofu & Flux](./crossplane-v25-vs-opentofu-and-flux-for-fleet-talos-and-cloudflare-infra-2026.md)).
- **Do NOT adopt Pulumi ESC** when you already run self-hosted **OpenBao + External Secrets Operator** ([Kyverno & ESO with OpenBao](./kyverno-114-to-120-cel-policies-and-external-secrets-operator-10-to-20-with-openbao-gcp-secret-manager-and-cve-2026-130877-on-talos-kubernetes-for-fleet-and-launchpad-2026.md)): ESC introduces a proprietary SaaS dependency and metered API billing for capabilities OpenBao provides openly under `MPL-2.0`.
- **Where Pulumi `3.283+` (Self-Hosted Backend) Makes Sense**: Only if a future `Launchpad` or `fleet` workflow needs programmatic **Automation API** orchestration (Go/TypeScript embedding IaC updates directly inside a service) with a self-hosted GCS/S3/Cloudflare R2 state backend and GCP KMS/passphrase encryption (`--plugin-checksums` enabled).

---

## 2. 2025–2026 Release & Platform Milestones

| Milestone / Version                              | Date                  | Key Capabilities & Operational Impact                                                                                                                                                                                                                                                                                                                                                       |
| ------------------------------------------------ | --------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **CDKTF Archived**                               | Dec 2025              | HashiCorp archived CDK for Terraform; Pulumi became the primary multi-language general-purpose IaC alternative ([Pulumi Blog](https://www.pulumi.com/blog/best-terraform-alternatives/)).                                                                                                                                                                                                   |
| **Pulumi `3.230.0`**                             | Apr 8, 2026           | Spring 2026 baseline along Pulumi's rapid weekly `3.x` cadence ([LibHunt Pulumi 3.230](https://sysadmin.libhunt.com/pulumi-changelog/3.230.0)).                                                                                                                                                                                                                                             |
| **Standalone `esc` CLI Retired**                 | Jul 2026              | `esc` commands folded into main Apache-2.0 `pulumi env` CLI; ESC backend remains closed-source SaaS ([FAUN ESC vs. Vault](https://faun.dev/toolbox/pulumi-esc-vs-vault/)).                                                                                                                                                                                                                  |
| **`pulumi env setup` & Arbitrary-Audience OIDC** | Sep 11 & Oct 15, 2026 | CLI-driven OIDC trust setup for AWS/Azure/GCP; ESC signs short-lived OIDC tokens for any custom audience with stable subject pinning ([Pulumi ESC Blog](https://www.pulumi.com/blog/eliminating-ci-secrets-with-pulumi-esc/)).                                                                                                                                                              |
| **Pulumi Cloud RBAC Overhaul**                   | Nov 23, 2026          | Built-in roles, single-stack sharing, automation service principals, and restricted default mode for new orgs ([Pulumi ESC Blog](https://www.pulumi.com/blog/eliminating-ci-secrets-with-pulumi-esc/)).                                                                                                                                                                                     |
| **Pulumi `3.283.0`**                             | Dec 23, 2026          | OpenTelemetry + Go execution trace working-set metrics (`#26196`); provider checksum verification & `--plugin-checksums` (`#26187`/`#26199`/`#26218`); Automation API expansion (`plugin`/`policy`/`package`/`stack`/`destroy`); 10+ secret-redaction, path-traversal, and DNS-rebinding security fixes ([Pulumi CHANGELOG.md](https://github.com/pulumi/pulumi/blob/master/CHANGELOG.md)). |

---

## 3. Architecture, Security Posture & Failure Modes

### 3.1 Engine, Automation API & Self-Hosted State vs. Pulumi Cloud

Pulumi separates its **Apache-2.0 CLI/Engine + Language SDKs** from its state/secrets backend:

- **Self-Hosted State Backends**: Supports object storage (`gs://`, `s3://`, `azblob://`, local filesystem) with pluggable secrets providers (`gcpkms://`, `awskms://`, `azurekeyvault://`, or passphrase with upgraded 16-byte salt in late 2026 `#26075`). Self-hosted mode avoids Pulumi Cloud licensing costs, **but** sacrifices Pulumi Cloud RBAC, drift detection UI, Insights, and Pulumi ESC.
- **Automation API**: Embeds the Pulumi engine programmatically inside Go, TypeScript, or Python services (late-2026 releases added generated `plugin`, `policy`, `package`, `stack`, `destroy`, `template`, and `insights` commands returning JSON by default `#25661`). This is Pulumi's clearest structural advantage over CLI-only OpenTofu when building custom internal developer platforms.

### 3.2 Late-2026 Security Lessons (Secret Redaction & Local Surface)

The December 2026 `3.283.0` changelog highlights recurring IaC secret-handling failure modes that apply to any self-hosted Pulumi setup ([Pulumi CHANGELOG.md](https://github.com/pulumi/pulumi/blob/master/CHANGELOG.md), [Pulumi Releases](https://github.com/pulumi/pulumi/releases)):

- **Diff & Log Leakage**: Secret archives in diffs (`#26251`), property names nested inside secrets (`#26193`), computed secret values in Go logs (`#26198`), and Node.js RPC debug logs (`#25834`) required explicit fixes. Always run `3.283.0+` in CI and avoid verbose debug logging on secret-bearing stacks.
- **Localhost & Workspace Attack Surface**: Local profiling (`#26250`) and `view-trace` (`#26284`) servers required DNS-rebinding and loopback-binding hardening, while stack names required workspace-escape validation (`#26248`).
- **Provider Supply Chain**: Enabling on-demand provider checksum verification (`#26199`) and `--plugin-checksums` (`#26218`) closes a long-standing gap compared to OpenTofu's `.terraform.lock.hcl`.

---

## 4. Comparison: Pulumi `3.283` + ESC vs. OpenTofu `1.13`, Crossplane `v2.5` & OpenBao

| Dimension                    | Pulumi `3.283.0` + ESC                                                       | OpenTofu `1.10`–`1.13.11`                                                   | Crossplane `v2.5` (+ Flux)                                          |
| ---------------------------- | ---------------------------------------------------------------------------- | --------------------------------------------------------------------------- | ------------------------------------------------------------------- |
| **Authoring Model**          | Real languages (Go, TS, Python, C#, Java) + `runtime: hcl`                   | Declarative HCL + ephemeral values                                          | Kubernetes CRDs / Namespaced XRs & MRs                              |
| **Licensing & Self-Hosting** | CLI/SDKs **Apache-2.0**; **ESC & Cloud are closed-source SaaS**              | **MPL-2.0** (Linux Foundation); 100% self-hostable                          | **Apache-2.0** (CNCF); 100% in-cluster                              |
| **State & Encryption**       | Self-hosted GCS/S3 + KMS/passphrase, or Pulumi Cloud                         | Built-in **client-side AES-GCM state encryption** (OpenBao / GCP KMS + AAD) | Kubernetes `etcd` (continuous reconciliation, no static state file) |
| **Secrets & Dynamic OIDC**   | Pulumi ESC (closed SaaS; free tier 25 secrets / 10k calls/mo)                | OpenBao / GCP KMS / native ephemeral values                                 | External Secrets Operator + OpenBao / GCP Secret Manager            |
| **Best Fit in `fleet`**      | Programmatic Go/TS **Automation API** workflows (self-hosted GCS/R2 backend) | **Primary bootstrap IaC** (GCP, Cloudflare, Talos, Nix cache)               | **Primary in-cluster reconciliation** for K8s-native resources      |

Cross-references in this catalog:

- [OpenTofu 1.10–1.13.11 (Client-Side State Encryption, OpenBao, GCP KMS, Ephemeral Values)](./opentofu-110-to-11311-2025-2026-client-side-state-encryption-openbao-gcp-kms-aad-oci-registries-ephemeral-values-and-vs-terraform-117-for-fleet-talos-and-cloudflare-2026.md)
- [Crossplane v2.5 vs. OpenTofu and Flux for `fleet`, Talos & Cloudflare](./crossplane-v25-vs-opentofu-and-flux-for-fleet-talos-and-cloudflare-infra-2026.md)
- [Crossplane v2.0–v2.5 (Namespaced XRs/MRs & Selective CRDs)](./crossplane-v20-to-v25-2025-2026-namespaced-xrs-mrs-selective-crds-operations-and-rbac-hardening-2026.md)
- [OpenBao 2.4–2.7.3 (Declarative Self-Init, Namespaces, CEL Policies, Postgres HA)](./openbao-24-to-273-2025-2026-declarative-self-init-namespaces-cel-policies-postgres-ha-and-valkey-plugin-2026.md)
- [Kyverno 1.14–1.20 & External Secrets Operator 1.0–2.0 with OpenBao](./kyverno-114-to-120-cel-policies-and-external-secrets-operator-10-to-20-with-openbao-gcp-secret-manager-and-cve-2026-130877-on-talos-kubernetes-for-fleet-and-launchpad-2026.md)

---

## 5. Concrete Recommendations for `developing-today/code` (`fleet` & `Launchpad`)

1. **Stay on OpenTofu `1.13` + OpenBao + Crossplane `v2.5` for `fleet`**: OpenTofu's built-in client-side AES-GCM state encryption (backed by GCP KMS or OpenBao) and fully open governance fit `fleet`'s zero-SaaS-lock-in posture better than Pulumi Cloud / ESC.
2. **Reserve Pulumi `3.283+` Strictly for Embedded Automation API Needs**: If `Launchpad` ever needs a Go or TypeScript control plane that dynamically provisions per-tenant Cloudflare/GCP resources via an embedded IaC library, use **Pulumi `3.283.0+`** with a **self-hosted GCS/R2 state backend**, **GCP KMS** secrets encryption, and **`--plugin-checksums`** pinned—skipping closed-source Pulumi ESC in favor of OpenBao/OIDC.

---

## 6. Primary Sources

- [Pulumi Upstream `CHANGELOG.md` (`v3.283.0`, Dec 23, 2026: `#26196`, `#26218`, `#26248`–`#26251`, `#26284`)](https://github.com/pulumi/pulumi/blob/master/CHANGELOG.md)
- [Pulumi GitHub Releases (`#26187`, `#26199`, `#26193`, `#26075`, `#25834`, Automation API)](https://github.com/pulumi/pulumi/releases)
- [Pulumi Official CLI Versions (`3.283.0` Current Stable)](https://www.pulumi.com/docs/install/versions/)
- [Pulumi Blog: How We Eliminated Long-Lived CI Secrets Across 70+ Repos (ESC OIDC, `pulumi env setup`, Cloud RBAC Nov 2026)](https://www.pulumi.com/blog/eliminating-ci-secrets-with-pulumi-esc/)
- [FAUN.dev: Pulumi ESC vs. Vault Comparison (2026, July 2026 `esc` CLI Retirement, Free-Tier Limits & Closed Service Boundary)](https://faun.dev/toolbox/pulumi-esc-vs-vault/)
- [Pulumi Blog: Best Terraform Alternatives in 2026 (Dec 2025 CDKTF Archival, `runtime: hcl`)](https://www.pulumi.com/blog/best-terraform-alternatives/)
- [Encore: Best OpenTofu Alternatives in 2026 (Dec 12, 2026)](https://encore.dev/articles/opentofu-alternatives)
- [Pulumi Blog: 17 Secrets Management Tools Compared (OpenBao 2.5.x & ESC Positioning)](https://www.pulumi.com/blog/secrets-management-tools-guide/)
