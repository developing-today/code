# Fleet v0.3 crate, API, and capability architecture — first slice

- **Status:** source-grounded design proposal for #9157; no runtime or production change is authorized.
- **Baseline:** developing-today/code main at `398412c3c6e5d79e06787b281d4a19429f288d28` (2026-12-04).
- **Sources:** merged v0.3 architecture specification and addendum, plus the merged Fleet multicall design record. PR #9245 remains a separate, unfinished design-completion track; this slice does not edit or depend on its branch.

## 1. Decision summary

1. Keep `pkgs/fleet/` as the self-contained Cargo workspace and keep `fleet` as the only CLI binary. New operations join its existing domain registry and feature matrix.
2. Preserve the current platform boundaries: `fleet-registry` owns command/capability metadata, `fleet-config` owns parsed policy/configuration, `fleet-secrets` owns the existing secret-by-name runtime contract, and `fleet-cert` owns certificate, trust, and PKI library behavior.
3. Keep domain APIs callable from Rust without a terminal, subprocess, or temporary file. The CLI is an adapter over those APIs; it does not contain a second implementation of generation, provider access, or certificate logic.
4. Add capabilities by optional Cargo feature. A binary reports compiled, invocation-profile, and configuration/policy capabilities separately. A declared capability is not evidence that a provider supports a particular operation.
5. Keep the current `fleet-connect`, `fleet-serve`, and full-client contracts. Define a minimal secret-consumer profile as a measured composition of existing features; do not add another Nix binary until a size and dependency measurement justifies it.
6. Do not split one crate per command or data noun. Add a `fleet-generate` library only for the stable, provider-independent generation API; keep SSH and iroh behind optional domain features until an external consumer or dependency-size measurement justifies separate crates.

These defaults are reversible. They preserve the existing multicall and size boundary while leaving room to split a library when its dependency graph or consumers provide evidence for doing so.

## 2. Current repository boundary

The following are current-main facts, not proposals:

| Existing component | Current responsibility and architecture consequence                                                                                                                                                                            |
| ------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `fleet-registry`   | Registry for domains, aliases, descriptions, and build capability reporting. Keep it available in every binary variant and free of provider I/O.                                                                               |
| `fleet-config`     | Shared configuration surface. Keep policy parsing separate from provider-specific credentials and runtime effects.                                                                                                             |
| `fleet-secrets`    | Existing name-only secret resolution, with redaction and no secret-value persistence. Preserve `fleet secrets get/list` behavior while extending the library behind it.                                                        |
| `fleet-cert`       | Existing reusable certificate/PKI library. Keep chain, trust, and X.509 policy here rather than moving it into the CLI.                                                                                                        |
| `fleet` package    | Existing multicall CLI and feature matrix, including `cert`, `generate`, `secrets`, `serve`, and `full`. Its current lib target is narrow; keep CLI parsing here and grow reusable facades only through deliberate API slices. |
| `fleet-queue`      | Contains separable client and broker roles. Keep the secrets broker service distinct from a future credential provider or certificate authority.                                                                               |

The workspace already separates domain crates from the binary. The current CLI manifest makes `full` the default developer/client build, `serve` the daemon composition, and `cert` and `generate` optional domains. The current multicall design sets a 1.5 MiB target and a 2 MiB hard cap for the stripped `fleet-connect` artifact. Those constraints are architecture contracts.

## 3. Proposed crate and module map

| Boundary | Owns | Does not own | Requirement and source |
| `fleet-registry` (existing) | Stable domain names, aliases, help descriptors, compiled-feature declarations, and machine-readable capability status. | Provider discovery, configuration reads, secret values, or policy decisions. | `PKI-060`; v0.3 spec §1 and multicall design §§1–2. |
| `fleet-config` (existing) | Configuration parsing, schema versions, profile selection, and policy inputs. | Provider SDKs, signing, secret storage, or ambient permission grants. | `PKI-060`; v0.3 spec §1 and multicall design §§1–2. |
| `fleet-secrets` (existing, extend in place first) | Secret references, safe read APIs, typed provider descriptors, capability reporting, provider selection policy, and typed errors. Add optional adapter features only after each provider contract is verified. | PKI signing, generic archive handling, or authority to export private material merely because a caller can read a reference. | `PKI-052`, `V3-S02`, `V3-S13`; v0.3 spec §§26, 34–35, 48.2. |
| `fleet-generate` (proposed, only if its public API is consumed outside the CLI) | Password, token, passphrase, and identifier generation; byte/encoding profiles; entropy seam; secret/public artifact classification. No provider or X.509 dependency. | Provider writes, certificate-chain policy, SSH installation, or automatic configuration changes. | `PKI-052`; v0.3 spec §§22–23, 26; addendum §9. |
| `fleet-cert` (existing) | X.509 keys and certificates, issuer/chain/trust operations, and certificate verification APIs. Add expensive algorithms/providers behind optional features. | CLI argument parsing, secret-provider fallback, or daemon lifecycle. | `PKI-052`, `PKI-060`, `V3-S14`; v0.3 spec §§3, 26, 48.2. |
| `fleet` command facade (proposed on the existing package) | Argument parsing, registry-based help, safe output rendering, and composition of the above APIs; promote a reusable facade only as stable domain APIs appear. | A parallel implementation of provider, generation, or PKI logic. | `PKI-048`, `PKI-049`, `PKI-052`, `PKI-063`; v0.3 spec §§25–28. |
| SSH and iroh domains (optional modules first) | Format-specific key and identity APIs, with their own typed capability requirements and serialization rules. | X.509 assumptions for native iroh identities or implicit filesystem/remote mutation. | `PKI-052`, `V3-S14`; v0.3 spec §§22–23, 26, 48.2. |

**Dependency direction:** command facade → domain API → platform/library traits. The registry may describe a feature but must not depend on its implementation crate. Provider adapters depend on the secret contract, not on the CLI. Certificate or generator libraries never call a shell command as their only public API. A provider-specific crate split is a later option when measured feature isolation, consumers, or license/security review show a real boundary.

## 4. Capabilities and permissions

Keep four sets distinct:

1. **Compiled capabilities** — domains and provider adapters linked into this artifact by Cargo features.
2. **Invocation profile** — the selected name-based profile and its limits for this process.
3. **Configured capabilities** — features enabled by configuration and local policy.
4. **Provider capabilities** — operations and constraints actually supported by one provider, vault, or project, including observed version, limits, consistency, and authentication scope.

A call is allowed only when its required capability is present in each applicable set. Use typed actions such as `Read`, `ListMetadata`, `Create`, `Update`, `Delete`, `ExportPrivate`, and `Sign`; a generic “secrets” capability is too broad. Public metadata and private bytes have separate access checks. Provider fallback is policy-controlled and records source, version, and staleness; it never means “try any provider that answers.” Unsupported capability and insufficient scope return typed errors and must not appear as success.

The registry remains informative even when a domain is absent: help and `fleet capabilities` show the domain as unavailable in that build, with a stable reason. Do not hide it or try to load an uncompiled provider at runtime.

## 5. Library and CLI parity

Each domain operation has one Rust request/response API. CLI commands parse arguments into the same request type, call the API, and render the result. Services and other Rust programs call that API directly.

- Mutations return a structured receipt with the action, provider-native reference, before/after version where available, read-back result, and recovery or pending-action details.
- Read operations declare that they are read-only. Secret and private-key bytes are not included in default receipts, `Debug`, error text, or ordinary JSON/YAML output.
- CLI and library share typed errors and capability checks. A CLI-only warning is not an authorization check.
- The registry is the single source for command names, aliases, help, and build availability. Normalize aliases to one typed request before dispatch.
- Interactive prompts are not part of the library contract. Protected noninteractive mutations consume a validated, narrowly scoped approval object; a CLI flag alone does not grant a capability.

## 6. Build profiles and expected impact

| Profile                                                       | Composition                                                                                                                                                                      | Expected size/dependency impact                                                                                                                                                                      | Requirement and source                                         |
| ------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------- |
| `fleet-connect` (existing)                                    | `--no-default-features`; proxy-connect and the minimal registry/config surface.                                                                                                  | Must not link provider clients, PKI, generator, SSH, or iroh dependencies. Preserve the 1.5 MiB target and 2 MiB hard cap.                                                                           | `PKI-060`; v0.3 spec §1 and multicall design §2.               |
| `fleet-serve` (existing)                                      | `serve`: proxy/queue/secrets broker roles and search serve as currently defined.                                                                                                 | Daemon dependencies only. Do not add interactive client generation or PKI administration merely because the daemon uses the same binary.                                                             | `PKI-060`; multicall design §2.                                |
| `secrets-consumer` (proposed profile, not a new artifact yet) | `--no-default-features` plus the secret runtime and only the provider adapters selected for the application. Provider-specific feature names follow verified adapter boundaries. | Smaller than `full`; no archive, PKI, generation, shell, or broker features unless the consumer explicitly needs them. Measure linked dependencies and stripped size before publishing a Nix output. | `PKI-060`, `V3-S14`; v0.3 spec §§9, 48.2 and addendum §9.      |
| `fleet` / full admin client (existing)                        | Current `full` feature composition, including working-seat domains, `cert`, and `generate`.                                                                                      | Largest user-facing artifact. Optional cryptographic algorithms and provider adapters remain selectable so the default does not acquire every integration.                                           | `PKI-060`, `V3-S14`; v0.3 spec §§9, 48.1–48.2 and addendum §9. |

No new byte estimate is asserted for the proposed profile. Record stripped size, build features, dependency tree, and a representative startup/memory measurement when the composition is implemented. A regression in the `fleet-connect` budget is a release failure, not an acceptable tradeoff for convenience.

## 7. Requirement traceability

| Requirement                                                                         | Architecture response                                                                                                                         | Source                                     |
| ----------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------ |
| `PKI-060` — integrate with current registry, config, Nix, and domains               | Preserve `fleet-registry`, `fleet-config`, the existing `fleet` package, and the three current build contracts; additions stay feature-gated. | v0.3 spec §1; Fleet multicall design §§1–2 |
| `PKI-052` — composable Rust library for high-level operations and low-level streams | Public Rust APIs own domain work; CLI is a thin adapter and does not require a terminal.                                                      | v0.3 spec §26                              |
| `PKI-048` — archive and in-memory bundle APIs                                       | Keep serialization and output planning in reusable libraries; preserve in-memory sinks as an API contract.                                    | v0.3 spec §§25.3, 26                       |
| `PKI-049` — unattended scripts and structured input/output                          | Parse CLI forms into typed requests; share JSON/YAML result and error types with library calls.                                               | v0.3 spec §§25.1–25.4                      |
| `V3-S02` — exact provider capabilities and limits                                   | Provider capability reports are scoped to a provider/vault and distinguish unsupported operations from success.                               | v0.3 spec §48.2                            |
| `V3-S13` — typed errors                                                             | APIs distinguish absent provider, insufficient scope, unsupported operation, conflict, corrupt data, and throttling.                          | v0.3 spec §48.2                            |
| `V3-S14` — optional integrations                                                    | OpenBao, Cloudflare, fnox, SecureStore, and optional crypto providers do not enter baseline consumer builds.                                  | v0.3 spec §§38, 48.2                       |
| `PKI-063` — conditional and strict-negative tests                                   | Each feature profile has a test/size gate for present, unavailable, unauthorized, and unsupported capabilities.                               | v0.3 spec §28 and §48.2                    |

## 8. Chosen defaults and open questions

- **Keep `fleet-secrets` as the canonical read path.** Expand its typed contract without changing existing name-only lookup, redaction, or `get/list` semantics. Revisit a model/provider crate split only after a stable public API exists.
- **Do not add one crate per secret type or command.** `fleet-generate` is justified only if its provider-independent API has real consumers; otherwise keep its first implementation in the feature-gated `fleet` library until dependency and API evidence supports extraction.
- **Do not create a new Nix package for the minimal consumer now.** First define the Cargo feature set and measure its dependency tree, stripped size, and startup/memory behavior. The current source does not provide those measurements.
- **Keep SSH and iroh optional and type-distinct.** Their adapters may be extracted later if their dependency graphs or independent consumers warrant it. An iroh identity is not an X.509 key or chain.
- **Keep provider operations explicit.** No implicit write, export, signing, replication, or fallback permission follows from a successful read.

The remaining implementation decisions are provider feature names, exact public Rust type names, and whether SSH or iroh merits a dedicated crate. The default is to retain existing boundaries and add those splits only with an API consumer or measured dependency/size benefit.

## 9. First implementation sequence

1. Audit current-main command registry, Cargo features, and Nix outputs against this boundary map; record a pinned baseline before any implementation.
2. Specify and implement the typed capability descriptor and typed errors in the smallest existing library boundary, with tests for compiled/profile/config/provider mismatches.
3. Add one provider or generator API at a time behind an optional feature. Keep its CLI and direct Rust call on the same request/response path.
4. Record feature tree, stripped binary size, and the narrowest relevant latency/startup/memory measurements before adding a new packaged profile.
5. Reconcile this first-slice record against the broader design-completion work when that track lands; no runtime work in this document authorizes production credentials, vault writes, signing, or rotations.

## Sources

- `sources/fleet_architecture_spec_v0_3.md` — §§1, 9, 25–28, 34–39, 43, 48; requirement IDs PKI-048, PKI-049, PKI-052, PKI-060, PKI-063, V3-S02, V3-S13, V3-S14.
- `sources/ADDENDUM_secrets_architecture_performance_infrastructure.md` — §9 (Rust crate architecture, optional features, build profiles, API/CLI parity).
- `../../2026-11-04T11-45-48Z_design_fleet_multicall_binary/2026-11-04T11-45-48Z_design_fleet_multicall_binary.md` — §§1–2 (workspace and variant matrix).
- Current-main inventory checked at `398412c3c6e5d79e06787b281d4a19429f288d28`: `pkgs/fleet/Cargo.toml`, `pkgs/fleet/crates/fleet/Cargo.toml`, and `pkgs/fleet/crates/{fleet-registry,fleet-config,fleet-secrets,fleet-cert}/Cargo.toml`.
