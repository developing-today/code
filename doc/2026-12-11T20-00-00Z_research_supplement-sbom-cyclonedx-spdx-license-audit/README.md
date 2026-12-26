# Research Supplement: SBOM Generation, License Policy Gates, and VEX Triage (Track G: G37-G39)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track G (G37 CycloneDX and SPDX SBOM generation for polyglot Rust/JS workspaces, G38 cargo-deny license and RustSec advisory policy gates, G39 OpenVEX exploitability triage for reducing scanner alert fatigue)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

ID ships a polyglot monorepo spanning Rust server/CLI binaries, WebAssembly targets, and TypeScript/web frontend bundles. Downstream self-hosters and enterprise evaluators increasingly require machine-readable dependency inventories and verifiable license/vulnerability postures:

1. How do CycloneDX and SPDX differ in data model, and which format best fits automated Rust and JavaScript release pipelines?
2. How can `cargo-deny` and the RustSec Advisory Database enforce reproducible license, duplicate-crate, and vulnerability gates in CI without breaking offline or air-gapped builds?
3. How does OpenVEX let maintainers publish machine-readable "not affected" justifications so downstream scanners stop flagging unreachable transitive CVEs?

## 2. Primary Source Findings

### 2.1 CycloneDX vs. SPDX for Polyglot Workspaces (G37)

CycloneDX and SPDX are the two dominant Software Bill of Materials (SBOM) standards (see [CycloneDX Specification Overview](https://cyclonedx.org/specification/overview/) and [SPDX Specifications](https://spdx.dev/use/specifications/)).

- **CycloneDX strengths**: Purpose-built for application security and supply-chain analysis, with native JSON/XML schemas for dependency graphs, cryptographic hashes, Package URLs (`pkg:cargo/...`, `pkg:npm/...`), services, and embedded Vulnerability Exploitability eXchange (VEX) records. Tooling such as `cargo-cyclonedx` generates per-crate or workspace BOMs directly from `Cargo.lock` without recompiling.
- **SPDX strengths**: ISO/IEC 5962 international standard with deep legal and license-expression heritage (`MIT OR Apache-2.0`). SPDX 3.0 modularizes profiles (Software, Security, Build) to bridge compliance and security use cases.
- **Workspace takeaway**: Emit a CycloneDX JSON SBOM per release artifact directly from locked dependency graphs (`Cargo.lock` and JS lockfiles) so both security scanners and package-URL consumers get deterministic component trees, while retaining canonical SPDX license expressions on every component.

### 2.2 `cargo-deny` and RustSec Policy Gates (G38)

`cargo-deny` audits Cargo dependency graphs across four dimensions: advisories, bans (duplicate versions or forbidden crates), licenses, and sources (allowed registries and git repositories) (see [cargo-deny Book](https://embarkstudios.github.io/cargo-deny/) and [RustSec Advisory Database](https://rustsec.org/)).

- **License allowlists**: Explicitly allow permissive OSI licenses (e.g., `MIT`, `Apache-2.0`, `BSD-3-Clause`, `ISC`, `Unicode-3.0`) and flag copyleft or unknown licenses at PR time rather than release time.
- **Advisory and unmaintained tracking**: Separating `vulnerability = "deny"` from `unmaintained = "warn"` prevents sudden CI lockups when a transitive crate enters maintenance mode while still blocking known security defects.
- **Duplicate crate budgets**: Tracking multiple major versions of heavy crates (such as TLS, HTTP, or async runtimes) keeps binary sizes and compile times bounded across workspace packages.

### 2.3 OpenVEX Exploitability Triage (G39)

Static SBOM scanners frequently generate false positives when a vulnerability lives in an unused feature flag, a test-only dependency, or a code path unreachable in the deployed binary. OpenVEX provides a minimal JSON-LD document format for asserting vulnerability status (`not_affected`, `affected`, `fixed`, `under_investigation`) with standardized justifications such as `vulnerable_code_not_present` or `vulnerable_code_not_in_execute_path` (see [OpenVEX Specification](https://github.com/openvex/spec)).

- **Operational benefit**: Shipping a versioned `vex.openvex.json` alongside each release SBOM allows downstream operators to feed both artifacts into their scanner and suppress triaged non-issues automatically, instead of answering repeated ad-hoc security questionnaires.

## 3. Design Implications for ID

| Concern              | Recommended Default for ID                                           | Trade-Off / Guardrail                                                                 |
| :------------------- | :------------------------------------------------------------------- | :------------------------------------------------------------------------------------ |
| SBOM format          | CycloneDX JSON per release binary + JS bundle                        | Keep SPDX license identifiers canonical inside every component entry                  |
| CI policy gate       | `cargo-deny` checking licenses, sources, and RustSec vulnerabilities | Pin advisory DB fetch behavior in CI; allow explicit expiry-dated ignores             |
| Duplicate crates     | Warn on multiple major versions of core crypto/TLS/HTTP crates       | Avoid hard-failing on benign small utility duplicates until workspace converges       |
| Transitive CVE noise | Maintain a release-attached OpenVEX document for triaged non-issues  | Require a concrete justification code and linked issue for every `not_affected` entry |

## 4. Open Questions and Follow-Up Hooks

- Should ID embed compressed dependency metadata inside compiled Rust release binaries (e.g., via `cargo-auditable`) in addition to publishing detached CycloneDX JSON files?
- Which release workflow step should merge Rust (`Cargo.lock`) and web frontend lockfile BOMs into a single release-level SBOM manifest?

## 5. Primary Sources

1. [CycloneDX Specification Overview](https://cyclonedx.org/specification/overview/)
2. [SPDX Specifications](https://spdx.dev/use/specifications/)
3. [cargo-deny Book](https://embarkstudios.github.io/cargo-deny/)
4. [RustSec Advisory Database](https://rustsec.org/)
5. [OpenVEX Specification](https://github.com/openvex/spec)
   | Concern | Recommended Default for ID | Trade-Off / Guardrail |
   | :--- | :--- | :--- |
   | SBOM format | CycloneDX JSON per release binary + JS bundle | Keep SPDX license identifiers canonical inside every component entry |
   | CI policy gate | `cargo-deny` checking licenses, sources, and RustSec vulnerabilities | Pin advisory DB fetch behavior in CI; allow explicit expiry-dated ignores |
   | Duplicate crates | Warn on multiple major versions of core crypto/TLS/HTTP crates | Avoid hard-failing on benign small utility duplicates until workspace converges |
   | Transitive CVE noise | Maintain a release-attached OpenVEX document for triaged non-issues | Require a concrete justification code and linked issue for every `not_affected` entry |
