# `id` Multi-Platform Opaque-Box E2E Test Harness

Zero-dependency, pure Node.js (`>=22.0.0`, ESM) opaque-box, requirement-driven E2E testing harness covering all 73 inventory features, 10 canonical suites, and Tiers 1–4 across `developing-today/code` and `developing-today/fleet`.

## Integrity & Read-Only Guarantees

- **Zero External NPM Dependencies:** Uses ONLY Node 22 built-ins (`fetch`, `WebSocket`, `WebAssembly`, `node:net`, `node:tls`, `node:http`, `node:crypto`, `node:child_process`) + locally verified VM tools (`/usr/bin/google-chrome`, `wasm-tools`, `cargo`, `git`, `openssl`, `ssh`, `python3`, `gdrive readonly`).
- **100% Read-Only on Target Repositories & Google Drive:** Never modifies `--target-repo`, `--fleet-repo`, `/home/antigravity/.local/patches/`, or Google Drive (only `gdrive readonly` is ever invoked; all temp state lives under `mktemp -d` and is cleaned in `finally`).
- **Honest Failure Policy:** Missing target binaries, crates, WASM bundles, routes, or servers MUST throw `MissingArtifactError` and record `FAIL` (`MISSING_ARTIFACT`). Selecting `0` tests exits `2`.
- **Uniform Context (No `isSelfTest` Backdoor):** Real runs and `--self-test` compliant/empty/mutated runs execute the exact same `runTests()` engine with identical `ctx` shape.

---

## CLI Usage

```bash
# Run the 4-phase self-test oracle (positive + negative probes, fixtures, empty-repo audit, mutations)
node bin/run-e2e.mjs --self-test --json -

# List discovered tests and feature coverage
node bin/run-e2e.mjs --list

# Run all tiers & suites against developing-today/code + developing-today/fleet
node bin/run-e2e.mjs --all \
  --target-repo /home/antigravity/developing-today/code \
  --fleet-repo /home/antigravity/developing-today/fleet \
  --base-ref main --head-ref HEAD \
  --drive-mode live --json report.json

# Run filtered tiers / suites / tests
node bin/run-e2e.mjs --tier 1,2 --suite platforms,permissions --timeout 30000
node bin/run-e2e.mjs --test renderer --json -
```

### Exit Codes

- `0`: Selected test count `> 0` and `failed === 0 && errored === 0`, or `--list`/`--help`, or 100% `--self-test` pass.
- `1`: One or more tests failed/errored, or a self-test check / negative mutation escaped.
- `2`: Invalid CLI flags, suite schema validation error, or filter matched `0` tests (outside `--list`).
- `130` / `143`: Interrupted by `SIGINT` (`130`) or `SIGTERM` (`143`) after best-effort temp-dir cleanup.

---

## Architecture & Probe Inventory

| Module                     | Purpose                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| -------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `bin/run-e2e.mjs`          | Executable CLI entrypoint (`--tier`, `--suite`, `--all`, `--test`, `--target-repo`, `--fleet-repo`, `--base-ref`, `--head-ref`, `--branch-name`, `--drive-mode`, `--drive-path`, `--http-url`, `--html-url`, `--gopher-addr`, `--gemini-addr`, `--gemini-alt-addr`, `--gemini-fingerprint`, `--gemini-alt-fingerprint`, `--telnet-addr`, `--ssh-addr`, `--ssh-host-key`, `--no-auto-serve`, `--json <path\|->`, `--list`, `--self-test`, `--timeout`/`--timeout-ms`, `--help`/`-h`). |
| `lib/runner.mjs`           | Uniform test execution engine (`createTestContext`, `runTests`, `formatHumanSummary`).                                                                                                                                                                                                                                                                                                                                                                                               |
| `lib/assertions.mjs`       | Structured error classes (`MissingArtifactError`, `E2EAssertionError`, `TimeoutError`, `ProtocolViolationError`) and assertion helpers (`assertZeroEscBytes`, `assertNoViolations`, `assertHasViolation`, etc.).                                                                                                                                                                                                                                                                     |
| `lib/targets.mjs`          | Toolchain PATH bootstrap, canonical suite/tier constants, read-only target discovery (`discoverTargets`, `requireAppTarget`, `requireWasmTarget`, `requireCratePath`, `requireEndpoint`).                                                                                                                                                                                                                                                                                            |
| `lib/live_bootstrap.mjs`   | Live multi-protocol `id serve` bootstrapper and spec-compliant test input staging (`blake3Bytes`, `blake3Hex`, `buildTiffExif`, `buildValidPngBytes`, `buildLiveTestInputArtifacts`, `bootstrapLiveIdServers`), invoked only from `bin/run-e2e.mjs` live runs (never from `--self-test`).                                                                                                                                                                                            |
| `suites/registry.mjs`      | Suite discovery, strict test-definition schema validation, filtering, and feature coverage calculation (`validateTestDefinition`, `discoverSuites`, `filterTests`, `computeFeatureCoverage`).                                                                                                                                                                                                                                                                                        |
| `lib/probes/wasm.mjs`      | `wasm-tools validate` + `print` zero-import verification, all 15 required ABI v1 exports (`memory` + 14 `web_*`, plus `plaza_*` required/optional export sets), `WasmAppSession`, `runWebWasmLifecycle`, Screen/Semantic JSON v1 validation (`length` vs `len`), and pure-JS synthetic WASM encoder (`buildSyntheticWasm`).                                                                                                                                                          |
| `lib/probes/stdio.mjs`     | Line-oriented stdio session runner (`runStdioSession`) with raw byte ESC `0x1B` / CSI `0x9B` detector (`scanAnsiEscapes`, `assertZeroEscBytes`).                                                                                                                                                                                                                                                                                                                                     |
| `lib/probes/http.mjs`      | Native `fetch` HTTP client, zero-WASM semantic HTML5 verifier (`assertNativeSemanticHtmlNoWasm`), WASM-in-HTML embed verifier (`assertWasmInHtmlEmbed`), native `WebSocket` helper, and mock loopback server.                                                                                                                                                                                                                                                                        |
| `lib/probes/dom.mjs`       | Offline `/usr/bin/google-chrome --headless=new` CDP controller over Node 22 `WebSocket`, enforcing `mobile: false` viewport emulation, responsive breakpoint verification (`verifyResponsiveBreakpoints`), real DOM `renderer.mjs` span verification (`verifyRendererScreenSpans`), and exit-before-rm cleanup.                                                                                                                                                                      |
| `lib/probes/gopher.mjs`    | RFC 1436 TCP client (`fetchGopher`), strict menu parser (`parseGopherMenu` checking `i`/`0`/`1`/`7`/`h`, CRLF, `.\r\n`), dot-unstuffer (`unstuffGopherText`), and mock Gopher server.                                                                                                                                                                                                                                                                                                |
| `lib/probes/gemini.mjs`    | TLS + SHA-256 TOFU client (`fetchGemini`) with mismatch rejection, status `10`/`11`/`20`/`30`/`4x`/`5x`/`6x` parser, Gemtext parser (`parseGemtext`), `openssl` self-signed cert helper, and mock TLS server.                                                                                                                                                                                                                                                                        |
| `lib/probes/telnet.mjs`    | RFC 854/857/858/1073/1091 IAC/NAWS/TTYPE state machine (`connectTelnet`, `encodeNaws`) enforcing the `#13929 Q4` plaintext-non-loopback security gate.                                                                                                                                                                                                                                                                                                                               |
| `lib/probes/ssh.mjs`       | RFC 4253 banner + `SSH_MSG_KEXINIT` probe (`probeSshBanner`), OpenSSH client runner (`runSshCommand` via `SSH_ASKPASS_REQUIRE=force` and `-o SetEnv=ID_DISPLAY=...`), Python 3.12 stdlib `pty` helper (`runPtyCommand`), and Ed25519 keygen.                                                                                                                                                                                                                                         |
| `lib/probes/rust.mjs`      | Ephemeral external offline Cargo contract probe (`runRustContractProbe` with pinned `1.99.1`, `CARGO_HOME=/opt/cargo`, shared `CARGO_TARGET_DIR`, classifying `MISSING_CRATE` / `MISSING_PUBLIC_API` / `COMPILE_ERROR` / `ASSERTION_FAILED`), `runCargoTest`, `parseAppToml`, and hermetic `spawnIdServe`.                                                                                                                                                                           |
| `lib/probes/git_drive.mjs` | `.conform.yaml` parser (`parseConformYaml`), commit/DCO verifier (`verifyCommitsConformAndDco`), `format-patch` oracle (`generateFormatPatches`), `PR_SERIES_MANIFEST` verifier (`verifyPrSeriesManifest`), tri-mode Drive parity verifier (`verifyDriveParity` supporting `live`/`local-dir`/`mock-json`), and read-only alternates `git am` replay (`verifyReadOnlyGitAmReplay`).                                                                                                  |

---

## Plugin Extension Contract (For Parallel E2E-2A/2B/2C/2D Sub-Orchestrators)

Zero edits to core E2E-1 files are required when adding domain suites, fixtures, or mutations:

### 1. Dropping in Test Suites (`suites/{tier1_2,tier3,tier4}/*.suite.mjs`)

Export `suiteMeta` and `getTests()`:

```js
export const suiteMeta = { name: "platforms", description: "..." };
export function getTests() {
  return [
    {
      id: "platforms.t1.wasm_abi_v1",
      tier: 1, // 1 | 2 | 3 | 4
      suite: "platforms", // one of the 10 canonical suites
      features: [59], // non-empty array of integers in 1..73
      edgeCases: ["EC-01"], // optional string[]
      title: "Verify roc-web-wasm ABI v1 zero-import lifecycle",
      tags: ["wasm", "abi"], // optional string[]
      async run(ctx) {
        // ctx: { repoRoot, fleetRoot, baseRef, headRef, driveMode, drivePath,
        //        endpoints, targets, tmpDir, timeoutMs, probes, assert, mkTempDir, note }
      },
    },
  ];
}
```

### 2. Dropping in Compliant Fixtures (`self-test/fixtures/*_fixtures.mjs`)

Export `async function setupFixtures(fixtureRoot, sharedCtx)` to augment `sharedCtx.targets`, `sharedCtx.endpoints`, files in `sharedCtx.repoRoot`, and push teardown callbacks into `sharedCtx.cleanups`.

### 3. Dropping in Targeted Mutations (`self-test/mutations/*_mutations.mjs`)

Export `function getMutations()` returning:

```js
[
  {
    id: "mut.platforms.buggy_renderer_len",
    suite: "platforms",
    targetTestIds: ["platforms.t1.renderer_length_spans"],
    description: "Inject s.len bug into renderer.mjs",
    async apply(compliantCtx, mutDir) {
      // Return { ctx: mutatedCtxOptions, cleanup?: async () => {} }
    },
  },
];
```

## Schedule & CI Governance

- Fleet schedule registry: [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md)
- Workspace CI check workflow: [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml)
- Patch-series exchange contract: [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md)

## Plaza, Web Wasm, and Stdio ABI Cross-References

The `lib/probes/wasm.mjs` and `lib/probes/stdio.mjs` probes validate guest artifacts against the pinned platform ABI contracts:

- **Plaza Wasm ABI (`roc-world`):** [`examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md) specifies exported linear `memory` and the 16 `plaza_*` host/guest symbols implemented across [`examples/roc-world/host/src/host.zig`](../../examples/roc-world/host/src/host.zig), [`examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc), and [`crates/id-worlds/src/sandbox.rs`](../../crates/id-worlds/src/sandbox.rs).
- **Web Wasm ABI (`roc-web-wasm`):** [`examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) specifies exported linear `memory` and the 14 `web_*` exports implemented across [`examples/roc-web-wasm/host/src/host.zig`](../../examples/roc-web-wasm/host/src/host.zig) and [`examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc).
- **Stdio platform (`roc-stdio`):** [`examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) exposes the 3 pure guest entrypoints (`roc_init`, `roc_update`, `roc_view`).
