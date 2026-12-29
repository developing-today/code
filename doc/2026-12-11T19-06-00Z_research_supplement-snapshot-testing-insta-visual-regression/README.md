# Research Supplement: Structured Output Snapshots, Golden Wire Fixtures, and UI Verification (Track I: I34-I36)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track I (I34 Rust insta structured output snapshots, I35 golden wire-protocol compatibility test vectors, I36 Playwright ARIA tree and visual baseline testing)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

ID spans Rust protocol encoders, CLI diagnostics, and web or native interfaces where maintaining large sets of manual field assertions is costly, while naive raw string or bitmap comparisons break easily across machines:

1. How does the Rust `insta` library organize structured YAML and JSON snapshot files for deterministic regression testing?
2. Why do checked-in golden binary test vectors catch wire-format and schema compatibility regressions across releases?
3. How do Playwright ARIA tree assertions complement bitmap baselines across Linux, macOS, and Windows test runners?

## 2. Primary Source Findings

### 2.1 Rust `insta` Structured Snapshots (I34)

The `insta` crate serializes test outputs into human-readable `.snap` files (YAML, JSON, RON, or debug text) and compares subsequent runs against those checked-in baselines (see [insta Snapshot Testing](https://insta.rs/), [insta Crate Docs](https://docs.rs/insta/latest/insta/), and [mitsuhiko/insta Repository](https://github.com/mitsuhiko/insta)).

- **Normalization for determinism**: Normalizing ephemeral fields such as wall-clock timestamps, random IDs, and local filesystem paths, along with sorting map keys prior to comparison, keeps `.snap` files identical across developer workstations and CI runners.
- **Scoped baselines**: Keeping each baseline focused on a single cohesive output such as a parsed syntax tree, diagnostic summary, or serialized record makes diffs straightforward during code review.

### 2.2 Golden Wire-Protocol Test Vectors (I35)

For durable journals, signed capability envelopes, and RPC messages, storing immutable binary test vectors from previous releases ensures that refactoring internal Rust structs or upgrading serialization libraries preserves wire compatibility.

- **Round-trip checks**: Test suites decode historical binary vectors using the current parser to verify backward compatibility and verify that re-encoding canonical test vectors produces the identical SHA-256 digest.

### 2.3 Playwright ARIA Trees and Visual Baselines (I36)

Playwright provides both bitmap comparisons (`toHaveScreenshot`) and structural accessibility-tree assertions (`toMatchAriaSnapshot`) (see [Playwright Visual Comparisons](https://playwright.dev/docs/test-snapshots) and [Playwright ARIA Snapshots](https://playwright.dev/docs/aria-snapshots)).

- **Cross-OS consistency**: Bitmap diffs are sensitive to host font hinting and GPU rasterizer differences, so teams typically generate bitmap baselines inside a single pinned Linux container. ARIA tree baselines compare semantic roles, headings, labels, and control states consistently across all operating systems.

## 3. Comparative Summary

| Verification Layer           | Comparison Unit      | Cross-OS Stability     | Primary Regression Caught                       |
| ---------------------------- | -------------------- | ---------------------- | ----------------------------------------------- |
| `insta` structured snapshots | Normalized YAML/JSON | High                   | CLI, AST, and diagnostic format changes         |
| Golden wire vectors          | Exact bytes          | 100% deterministic     | Wire layout and signature digest breaks         |
| Playwright ARIA snapshots    | Semantic tree        | High across OSes       | Missing labels, broken roles, UI structure bugs |
| Playwright visual baselines  | Rendered pixels      | Pinned Linux container | CSS layout, overlap, and spacing bugs           |

## 4. Design Takeaways for ID

1. **Normalize ephemeral fields in `insta` baselines**: Sort map keys and normalize timestamps and random IDs so Rust snapshot suites remain reproducible on every host.
2. **Freeze append-only binary test vectors per schema version**: Retain canonical byte fixtures for every released journal and capability format so decoding regressions fail immediately in CI.
3. **Pair cross-platform ARIA baselines with containerized pixel checks**: Run semantic ARIA verification on all platforms and run pixel comparisons inside one pinned container image.

## 5. References

1. [insta: Snapshot Testing for Rust](https://insta.rs/)
2. [insta Crate Documentation](https://docs.rs/insta/latest/insta/)
3. [mitsuhiko/insta GitHub Repository](https://github.com/mitsuhiko/insta)
4. [Playwright Visual Comparisons Documentation](https://playwright.dev/docs/test-snapshots)
5. [Playwright ARIA Snapshots Documentation](https://playwright.dev/docs/aria-snapshots)
