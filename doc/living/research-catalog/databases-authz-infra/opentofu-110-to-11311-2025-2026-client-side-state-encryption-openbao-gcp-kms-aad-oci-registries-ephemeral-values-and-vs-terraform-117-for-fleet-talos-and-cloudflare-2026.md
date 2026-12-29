# OpenTofu (1.10–1.13.11, 2025–2026): Client-Side State/Plan Encryption (GCP KMS / OpenBao AAD), OCI Registries, Ephemeral Write-Only Attributes, Dynamic `prevent_destroy`, and One-Way State Migration vs. Terraform (1.15–1.17.3) for `Fleet`, Talos, and Cloudflare

- **Lane**: Research Library Lane 4 — Databases, AuthZ & Infra
- **Batch**: `research-library-lane4-b099-v1`
- **Researched**: 2026-12-26
- **Scope**: Infrastructure as Code (IaC) control plane for GCP, Cloudflare, Talos Linux, Sidero Omni, OpenBao, and `Fleet`
- **Tracking**: `Refs #20785`

## Executive Summary

By December 2026, **OpenTofu `1.13.11`** (released November 30, 2026) and **HashiCorp Terraform `1.17.3`** (released December 2, 2026) have evolved from a license fork into genuinely distinct Infrastructure-as-Code engines. For `developing-today/code`—where `Fleet` manages bare-metal/VM Talos Linux clusters, Sidero Omni control planes, OpenBao secret stores, GCP projects, and Cloudflare edge resources—OpenTofu `1.13.x` delivers four capabilities that directly close operational gaps in bootstrap and Day-1 provisioning:

1. **Native client-side state and plan encryption with KMS AAD (`1.7` → `1.13`)**: Encrypts state files, saved plan files, and `terraform_remote_state` reads before bytes ever leave the runner, supporting GCP KMS authenticated data, AWS KMS encryption context, and OpenBao associated data (`1.13.0`).
2. **OCI registry distribution and native S3 locking (`1.10`)**: Distributes internal provider binaries and module bundles via standard OCI registries (Artifact Registry, GHCR, or self-hosted mirrors) and eliminates DynamoDB lock tables for S3-compatible state backends.
3. **Ephemeral resources, write-only attributes, and lifecycle ergonomics (`1.11`–`1.12`)**: Keeps Talos bootstrap secrets, OpenBao tokens, and Cloudflare API keys out of state snapshots, replaces `count = var.x ? 1 : 0` hacks with `enabled`, adds expression-driven dynamic `prevent_destroy`, and emits machine-readable JSON via `-json-into=FILENAME` without suppressing human terminal output.
4. **Permissive MPL 2.0 governance**: Hosted under the Linux Foundation / CNCF Sandbox with **3,900+ providers** and **23,600+ modules**, avoiding BSL 1.1 commercial restrictions and the March 2026 retirement of the HCP Terraform free tier.

Two operational constraints require explicit discipline in `developing-today/code`:

- **Short minor-release support windows**: OpenTofu `1.11` reached EOL on August 1, 2026; **`1.12` reaches EOL on February 1, 2027**; and **`1.13` reaches EOL on August 1, 2027**. Plan routine minor upgrades every 6–10 months.
- **One-way state migration**: OpenTofu reads existing Terraform state cleanly (`tofu init -upgrade` → `tofu plan` → `tofu apply`), but once OpenTofu writes state, OpenTofu's own documentation warns that Terraform may not reliably read it back.

---

## Governance, License & Version Cadence (December 2026)

| Dimension                     | OpenTofu (`1.13.11`)                                                                       | HashiCorp Terraform (`1.17.3`)                                |
| ----------------------------- | ------------------------------------------------------------------------------------------ | ------------------------------------------------------------- |
| **License & Steward**         | **MPL 2.0** (Linux Foundation / CNCF Sandbox with special CNCF license exception)          | **BSL 1.1** (HashiCorp, acquired by IBM in February 2025)     |
| **Latest Release (Dec 2026)** | **`1.13.11`** (Nov 30, 2026; `1.13.10` on Nov 23 patched a Go toolchain security advisory) | **`1.17.3`** (Dec 2, 2026)                                    |
| **Registry Ecosystem**        | **3,900+ providers**, **23,600+ modules**                                                  | HashiCorp Registry (HCP Terraform free tier ended March 2026) |
| **Support Window / EOL**      | `1.11` EOL Aug 1, 2026; **`1.12` EOL Feb 1, 2027**; **`1.13` EOL Aug 1, 2027**             | Commercial/enterprise lifecycle via IBM/HashiCorp             |

_Sources: [StackGuardian (Aug 21, 2026)](https://www.stackguardian.io/post/opentofu-vs-terraform), [Scalr (Dec 4, 2026)](https://scalr.com/learning-center/opentofu-vs-terraform), [Oreon IT (Dec 14, 2026)](https://www.oreonit.com/terraform-vs-opentofu/), [Hidde de Smet (Nov 23, 2026)](https://hiddedesmet.com/opentofu-beyond-the-terraform-fork), [MeteorOps (Dec 10, 2026)](https://meteorops.com/blog/opentofu-vs-terraform), [OpenTofu GitHub Releases](https://github.com/opentofu/opentofu/releases)._

---

## OpenTofu Release Evolution (`1.7` through `1.13.11`)

| Release                 | Date            | Key Capabilities & Operational Changes                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| ----------------------- | --------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`1.7`**               | Apr 2024        | Native **client-side state & plan encryption** (PBKDF2, AWS KMS, GCP KMS, Azure Key Vault, OpenBao, Vault Transit); independent policies for state, saved plans, and `terraform_remote_state`.                                                                                                                                                                                                                                                                                                                                           |
| **`1.8`**               | Jul 2024        | Early/dynamic evaluation of variables and locals inside `backend` blocks and module `source` attributes.                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| **`1.9`–`1.10`**        | Jun 2025        | `-exclude`, `-target-file`, and `-exclude-file` flags; **OCI registry support** for providers and modules; **native S3 state locking** without DynamoDB.                                                                                                                                                                                                                                                                                                                                                                                 |
| **`1.11`**              | Dec 2025        | **Ephemeral resources & write-only attributes** (keeping secrets out of state); **`enabled` lifecycle meta-argument** replacing `count = var.x ? 1 : 0`.                                                                                                                                                                                                                                                                                                                                                                                 |
| **`1.12`**              | May 14, 2026    | **Dynamic `prevent_destroy`** (expression/variable-driven); **`-json-into=FILENAME`** (human terminal output + simultaneous machine JSON); cross-platform provider checksums on `tofu init`.                                                                                                                                                                                                                                                                                                                                             |
| **`1.13.0`**            | Sep 30, 2026    | Official **Windows ARM64** builds; **`convert` & `assume...`** planning functions; experimental built-in linting (`-lint`) and Symbol Libraries; **KMS AAD extensions** (GCP KMS authenticated data, AWS KMS encryption context, OpenBao associated data); security fixes (`connection.script_path` injection closed, SSH proxy errors report cleanly instead of crashing). **Breaking changes**: `winrm` provisioner removed (use OpenSSH), `base64gzip` output changed, macOS 13 Ventura minimum, last release shipping 32-bit builds. |
| **`1.13.10`–`1.13.11`** | Nov 23–30, 2026 | Patch releases addressing a Go toolchain security advisory (`1.13.10`) and stability fixes (`1.13.11`).                                                                                                                                                                                                                                                                                                                                                                                                                                  |

_Sources: [OpenTofu State & Plan Encryption Docs](https://opentofu.org/docs/language/state/encryption/), [3iDATA (May 31, 2026)](https://3idata.com/blog/terraform-vs-opentofu-2026/), [OpenTofu: The Definitive Reference (Dec 18, 2026)](https://leanpub.com/opentofuthedefinitivereference/sample.pdf), [OpenTofu Blog (Dec 9, 2026)](https://opentofu.org/blog/), [DevToolHub (Oct 8, 2026)](https://devtoolhub.com/opentofu-1-13-whats-new/)._

---

## Client-Side State & Plan Encryption (`1.7` → `1.13` KMS AAD)

OpenTofu encrypts state and saved plan payloads on the client prior to backend transmission. Unlike backend-only SSE-KMS (where anyone with bucket read permissions and KMS decrypt receives plaintext), client-side encryption decouples object-store read access from decryption authority and cryptographically binds ciphertext to a specific workspace when paired with `1.13` Additional Authenticated Data (AAD).

### Key Operational Invariants

1. **Separate policies per artifact**: Configure `state`, `plan`, and `remote_state_data_sources` explicitly inside `terraform { encryption { ... } }`. Enabling encryption on `state` does not automatically encrypt saved `.tfplan` files unless `plan` is configured.
2. **Never rename key providers or encryption methods in place**: OpenTofu records the provider/method identifiers in the encrypted envelope metadata. To rotate keys or migrate from GCP KMS to OpenBao (or vice versa), introduce a new key provider/method and keep the previous method inside a `fallback { ... }` block until every state file has been rewritten.
3. **One KMS key per state file**: Avoid sharing a single KMS key across environments or unrelated blast-radius domains; pair per-workspace KMS keys with `1.13` AAD (`additional_authenticated_data` / `associated_data` / `encryption_context`) to prevent cross-state ciphertext substitution attacks.
4. **Use `encrypted_metadata_alias` for cross-project metadata stability**: When multiple root modules share or consume encrypted remote state across projects, `encrypted_metadata_alias` fixes the metadata key identifier so consumers can decrypt consistently without brittle provider naming coupling.

### Reference Pattern: GCP KMS Primary + OpenBao Transit Fallback with `1.13` AAD

```hcl
terraform {
  required_version = ">= 1.13.11, < 1.14.0"

  encryption {
    key_provider "gcp_kms" "fleet_primary" {
      kms_encryption_key = var.gcp_kms_crypto_key_id
      key_length         = 32
      # OpenTofu 1.13+: bind ciphertext to this exact environment/stack
      additional_authenticated_data = base64encode("fleet:${var.env}:${var.stack}")
    }

    key_provider "openbao" "homelab_transit" {
      address    = var.openbao_addr
      mount_path = "transit"
      key_name   = "opentofu-${var.env}-${var.stack}"
      # OpenTofu 1.13+: OpenBao Transit associated data binding
      associated_data = base64encode("fleet:${var.env}:${var.stack}")
    }

    method "aes_gcm" "primary" {
      keys = key_provider.gcp_kms.fleet_primary
    }

    method "aes_gcm" "fallback_openbao" {
      keys = key_provider.openbao.homelab_transit
    }

    state {
      method   = method.aes_gcm.primary
      enforced = true
      fallback {
        method = method.aes_gcm.fallback_openbao
      }
    }

    plan {
      method   = method.aes_gcm.primary
      enforced = true
    }
  }
}
```

> **Note**: Verify exact provider-attribute spelling for your target `1.13.x` minor/patch build against the [OpenTofu State & Plan Encryption Docs](https://opentofu.org/docs/language/state/encryption/) before rolling into CI, and test rollover in a disposable bucket before enabling `enforced = true` on production state.

---

## OCI Registries, Ephemeral Values & Day-2 Ergonomics (`1.10`–`1.12`)

- **OCI Registry Distribution (`1.10`)**: OpenTofu can pull both providers and modules from OCI-compliant registries. For `developing-today/code`, this lets `Fleet` pin curated provider builds (e.g., `cloudflare`, `talos`, `google`, `openbao`) and versioned infra modules in GCP Artifact Registry or GHCR alongside container images—removing ad-hoc Git SSH keys and registry rate-limit fragility in CI.
- **Native S3 State Locking (`1.10`)**: S3-compatible backends (including AWS S3 and S3-compatible object stores that implement conditional writes) no longer require a separate DynamoDB table for state locks, simplifying minimal bootstrap topologies.
- **Ephemeral Resources & Write-Only Attributes (`1.11`)**: Ephemeral blocks and write-only resource attributes pass short-lived credentials (OpenBao dynamic leases, Talos machineconfig secrets, Cloudflare API tokens) directly to provider APIs during apply without persisting them into `terraform.tfstate`. Combined with client-side encryption, this provides defense-in-depth rather than relying on encryption alone to hide long-lived secrets in state.
- **`enabled` Lifecycle Meta-Argument (`1.11`) & Dynamic `prevent_destroy` (`1.12`)**:
  - `lifecycle { enabled = var.enable_observability }` replaces `count = var.enable_observability ? 1 : 0` and eliminates `[0]` index churn in state addresses.
  - `lifecycle { prevent_destroy = var.env == "prod" }` lets a single shared module enforce destroy protection on production Cloudflare zones, GCP KMS keys, and Talos control-plane nodes while still allowing ephemeral staging/PR environments to tear down cleanly.
- **`-json-into=FILENAME` & Cross-Platform Checksums (`1.12`)**: CI pipelines can stream readable terminal diffs to logs while writing structured JSON plan/apply output to disk for OPA/Conftest policy gates (see [OPA `v1`–`v1.23`](./opa-v1-to-v123-rego-v1-wasm-compiler-partial-eval-and-2026-advisories-2026.md)). Cross-platform checksums in `.terraform.lock.hcl` during `tofu init` stop macOS/Linux/Windows ARM64 developer machines from fighting over lockfile diffs.
- **Targeting Hygiene (`1.9`–`1.10`) & Experimental Linting (`1.13`)**: `-exclude` and `-exclude-file` are safer than `-target` during incident recovery because they keep the full dependency graph intact except for an explicitly quarantined component. OpenTofu `1.13` also introduces `convert` / `assume...` planning functions and experimental built-in `-lint` + Symbol Libraries worth tracking for future `tflint` consolidation.

---

## Divergence Matrix: OpenTofu `1.13.11` vs. Terraform `1.15`–`1.17.3`

| Capability                                           | OpenTofu (`1.13.11`)                | Terraform (`1.15`–`1.17.3`)        | Impact on `developing-today/code`                                        |
| ---------------------------------------------------- | ----------------------------------- | ---------------------------------- | ------------------------------------------------------------------------ |
| **Client-side state & plan encryption (+ KMS AAD)**  | Native (`1.7`–`1.13`)               | Not built into CLI                 | **High** — protects GCS/R2 state and CI plan artifacts end-to-end        |
| **Dynamic variables/locals in `backend` & `source`** | Native (`1.8`)                      | Restricted (static backend blocks) | **High** — eliminates Terragrunt/wrapper boilerplate across `Fleet` envs |
| **`provider` `for_each`**                            | Native                              | Not available                      | **Medium** — cleaner multi-region GCP / multi-zone Cloudflare configs    |
| **OCI registries for providers & modules**           | Native (`1.10`)                     | Not native in OSS CLI              | **High** — unified supply chain with Artifact Registry / GHCR            |
| **`-exclude` / `-exclude-file`**                     | Native (`1.9`–`1.10`)               | Not available                      | **Medium** — safer blast-radius isolation during cluster incidents       |
| **Ephemeral resources & write-only attributes**      | Native (`1.11`)                     | Native (`1.10`–`1.11`)             | **Parity** — keep Talos/OpenBao/Cloudflare secrets out of state          |
| **Dynamic `prevent_destroy` & `enabled`**            | Native (`1.11`–`1.12`)              | Partial/divergent syntax           | **Medium** — single module for prod vs. ephemeral staging                |
| **HCP Stacks, `actions`, `terraform query`**         | Not present                         | Terraform-only (`1.14`–`1.17`)     | **Low** — `Fleet` uses Flux/Crossplane for Day-2 reconciliation          |
| **Import blocks inside child modules**               | Not present                         | Terraform-only                     | **Low** — root-module imports suffice for bootstrap stacks               |
| **Terraform Policy (`1.17`, Oct 2026)**              | Use OPA / Conftest via `-json-into` | Terraform-only (`1.17`)            | **Low** — repo already standardizes on OPA Rego v1                       |

_Sources: [MeteorOps (Dec 10, 2026)](https://meteorops.com/blog/opentofu-vs-terraform), [Encore.dev (Nov 5, 2026)](https://encore.dev/articles/opentofu-vs-terraform), [Scalr (Dec 4, 2026)](https://scalr.com/learning-center/opentofu-vs-terraform), [Oreon IT (Dec 14, 2026)](https://www.oreonit.com/terraform-vs-opentofu/)._

---

## One-Way State Migration Warning & Safe Cutover Checklist

OpenTofu reads existing Terraform state seamlessly, but **migration is effectively one-way once OpenTofu writes state**: OpenTofu's documentation explicitly warns that HashiCorp Terraform may not reliably read state files written by OpenTofu ([MeteorOps](https://meteorops.com/blog/opentofu-vs-terraform); [Encore.dev](https://encore.dev/articles/opentofu-vs-terraform)).

### Cutover Procedure for Existing Stacks

1. **Snapshot & version-lock remote state**: Take an immutable backup of the remote state object (GCS object versioning / R2 versioned backup) and freeze concurrent CI applies.
2. **Audit `1.13` breaking changes first**: Confirm zero `winrm` provisioners (migrate to OpenSSH), verify no checksum/hash assertions depend on pre-`1.13` `base64gzip` output, and confirm developer/CI hosts meet macOS 13+ or 64-bit Linux/Windows ARM64 requirements.
3. **Run non-destructive validation**:
   ```bash
   tofu init -upgrade
   tofu plan -json-into=plan.json
   ```
   Confirm zero unexpected replacements before touching state.
4. **Apply and enable encryption in a dedicated second step**: Perform the binary switch (`tofu apply`) first; enable client-side encryption (with `fallback` + `unencrypted` migration block) as a separate, auditable PR so rollback semantics remain crystal clear.

---

## Architecture Recommendations for `developing-today/code` (`Fleet`, Talos & Cloudflare)

1. **Maintain a strict Day-0/Day-1 vs. Day-2 boundary**: Use **OpenTofu `1.13.11`** strictly for Day-0/Day-1 foundational infrastructure—GCP projects/IAM/KMS, Cloudflare zones/DNS/R2/Basin pipelines, Sidero Omni host pools, and initial Talos Linux `1.15` bootstrap—while handing Day-2 Kubernetes workloads and continuous drift reconciliation to **Flux `2.10` / Crossplane `v2.5`** (see [Crossplane `v2.5` vs. OpenTofu and Flux](./crossplane-v25-vs-opentofu-and-flux-for-fleet-talos-and-cloudflare-infra-2026.md)).
2. **Adopt GCP KMS + OpenBao AAD state encryption**: Encrypt every `Fleet` state and saved plan file with per-stack GCP KMS keys bound via `1.13` AAD, with OpenBao `2.7.3` Transit as the self-hosted homelab/fallback key provider.
3. **Eliminate secret persistence with `1.11` ephemeral/write-only attributes**: Refactor Talos bootstrap tokens, SideroLink PSKs, and Cloudflare API tokens to ephemeral/write-only attributes so state backups cannot leak live credentials.
4. **Gate plans with `-json-into` + OPA Rego v1**: Emit `plan.json` in CI using `tofu plan -json-into=plan.json` and evaluate policy invariants (mandatory `prevent_destroy` on prod state/DNS, zero unencrypted state blocks, approved OCI module digests) with OPA `v1.23`.
5. **Pin and schedule `1.13` → `1.14` upgrades before August 1, 2027**: Pin `required_version = ">= 1.13.11, < 1.14.0"` today and schedule a tracked upgrade window in Q2 2027 well ahead of the `1.13` EOL date.

---

## Related Research Catalog Documents

- [Crossplane `v2.5` vs. OpenTofu and Flux for `Fleet`, Talos, and Cloudflare Infra (2026)](./crossplane-v25-vs-opentofu-and-flux-for-fleet-talos-and-cloudflare-infra-2026.md)
- [OpenBao `2.4` to `2.7.3` (2025–2026): Declarative Self-Init, Namespaces, CEL Policies, Postgres HA & Valkey Plugin](./openbao-24-to-273-2025-2026-declarative-self-init-namespaces-cel-policies-postgres-ha-and-valkey-plugin-2026.md)
- [OPA `v1` to `v1.23`: Rego v1, Wasm Compiler, Partial Eval & 2026 Advisories](./opa-v1-to-v123-rego-v1-wasm-compiler-partial-eval-and-2026-advisories-2026.md)
- [Talos Linux `1.15`: Post-Quantum CA (`P-384` / `ML-DSA`) & CIS v2 (2026 Refresh)](./talos-linux-115-post-quantum-ca-p384-ml-dsa-and-cis-v2-2026-refresh.md)
- [Cloudflare Basin Pipelines GA, Iceberg Sinks & `cf` CLI / `cloudflare.config.ts` (2026)](./cloudflare-basin-pipelines-ga-iceberg-sinks-and-cf-cli-cloudflare-config-ts-2026.md)
- [Sidero Omni `1.14` to `1.15.1`: FIPS, etcd CA Rotation, Host Pools & SideroLink PSK (2026)](./sidero-omni-114-to-1151-fips-etcd-ca-rotation-host-pools-and-siderolink-psk-2026.md)

---

## Primary Sources

- [OpenTofu State and Plan Encryption Documentation](https://opentofu.org/docs/language/state/encryption/)
- [OpenTofu GitHub Releases](https://github.com/opentofu/opentofu/releases)
- [OpenTofu Official Blog (Dec 9, 2026)](https://opentofu.org/blog/)
- [DevToolHub — OpenTofu 1.13: What's New (Oct 8, 2026)](https://devtoolhub.com/opentofu-1-13-whats-new/)
- [MeteorOps — OpenTofu vs. Terraform (Dec 10, 2026)](https://meteorops.com/blog/opentofu-vs-terraform)
- [Oreon IT — Terraform vs. OpenTofu (Dec 14, 2026)](https://www.oreonit.com/terraform-vs-opentofu/)
- [Scalr — OpenTofu vs. Terraform (Dec 4, 2026)](https://scalr.com/learning-center/opentofu-vs-terraform)
- [Hidde de Smet — OpenTofu: Beyond the Terraform Fork (Nov 23, 2026)](https://hiddedesmet.com/opentofu-beyond-the-terraform-fork)
- [Encore.dev — OpenTofu vs. Terraform (Nov 5, 2026)](https://encore.dev/articles/opentofu-vs-terraform)
- [StackGuardian — OpenTofu vs. Terraform (Aug 21, 2026)](https://www.stackguardian.io/post/opentofu-vs-terraform)
- [3iDATA — Terraform vs. OpenTofu 2026 (May 31, 2026)](https://3idata.com/blog/terraform-vs-opentofu-2026/)
- [OpenTofu: The Definitive Reference (Sample PDF, Dec 18, 2026)](https://leanpub.com/opentofuthedefinitivereference/sample.pdf)
