# Research Supplement: OpenAPI 3.1, Schemathesis Fuzzing, and Contract Testing (Track I: I40-I42)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track I (I40 schema-first vs. code-first OpenAPI 3.1 and JSON Schema drift prevention, I41 automated property-based API fuzzing with Schemathesis to catch 500s and spec/runtime mismatches, I42 consumer-driven contract testing with Pact and breaking-change diff gates with oasdiff)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

ID serves web frontends, CLI tools, and external integrations over HTTP/JSON and WebSocket APIs. Hand-maintained API docs inevitably drift from Rust Axum/serde handlers, while unit tests on happy-path payloads miss edge-case serialization panics and accidental breaking changes:

1. How does OpenAPI 3.1's full JSON Schema 2020-12 alignment simplify generating and validating Rust/TypeScript wire contracts?
2. How does Schemathesis use an OpenAPI spec as a property-based test oracle to fuzz live HTTP endpoints automatically?
3. How do `oasdiff` breaking-change gates and Pact consumer-driven contracts prevent a server refactor from silently breaking older clients?

## 2. Primary Source Findings

### 2.1 OpenAPI 3.1 and JSON Schema Alignment (I40)

OpenAPI 3.1 aligns directly with JSON Schema Draft 2020-12, removing the legacy divergence around `nullable`, `$ref` sibling keywords, and tuple arrays (see [OpenAPI Specification v3.1.0](https://spec.openapis.org/oas/v3.1.0.html) and [What Is JSON Schema](https://json-schema.org/overview/what-is-jsonschema)).

- **Code-first + checked-in snapshot**: In Rust (`utoipa` / `schemars`), generating the OpenAPI 3.1 spec directly from serde request/response types and asserting in CI that the checked-in `openapi.json` matches the generated output eliminates manual spec drift while still making every wire-contract change visible in PR code review.

### 2.2 Property-Based API Fuzzing with Schemathesis (I41)

Schemathesis reads an OpenAPI or GraphQL schema and uses Hypothesis to synthesize thousands of edge-case requests (boundary integers, unicode/null bytes, missing optional fields, unexpected content types, stateful multi-step POST->GET->DELETE sequences) against a running server instance (see [Schemathesis Repository](https://github.com/schemathesis/schemathesis)).

- **Built-in failure oracles**: Automatically flags any unhandled `5xx` server error, response payload violating the declared response schema, undocumented status code, or invalid `Content-Type` header -- catching serde deserialization panics and missing error-mapping branches that hand-written tests overlook.

### 2.3 Breaking-Change Diff Gates (`oasdiff`) and Consumer Contracts (Pact) (I42)

Even when a server matches its updated OpenAPI spec, removing a field, tightening a type, or changing an enum variant still breaks deployed CLI/web clients.

- **Automated compatibility diffing**: `oasdiff breaking base.yaml revision.yaml` runs in CI in milliseconds and fails PRs that introduce backward-incompatible API changes (removed endpoints/fields, new required request fields, narrowed enums) unless explicitly versioned (see [oasdiff Repository](https://github.com/tufin/oasdiff)).
- **Consumer-driven contracts (Pact)**: When multiple independent clients consume a service, Pact lets each consumer publish the exact subset of fields and interactions it relies on, verifying provider builds against real consumer expectations without spinning up fragile full-stack staging environments (see [Pact Documentation](https://docs.pact.io/)).

## 3. Design Implications for ID

| Contract Gate          | Recommended Default for ID                                               | Trade-Off / Guardrail                                                                        |
| :--------------------- | :----------------------------------------------------------------------- | :------------------------------------------------------------------------------------------- |
| Spec generation        | Derive OpenAPI 3.1 from Rust serde types + commit generated spec to repo | CI fails if checked-in spec diverges from Rust types                                         |
| Breaking-change check  | Run `oasdiff breaking` against `origin/main` spec in PR CI               | Allows additive fields freely; flags breaking changes for explicit review/versioning         |
| Automated fuzzing      | Run Schemathesis against an ephemeral local ID server in CI/nightly      | Seed Hypothesis deterministically and assert zero `5xx` and 100% response-schema conformance |
| TypeScript client sync | Generate TS types from the checked-in OpenAPI spec                       | Eliminates hand-duplicated Rust/TS DTO definitions                                           |

## 4. Open Questions and Follow-Up Hooks

- Should ID check in a generated `openapi.json` snapshot for its HTTP API and gate PRs with `oasdiff breaking`?
- Which stateful API flows (e.g., create doc -> add tag -> query -> rename -> delete) should be annotated with OpenAPI `links` so Schemathesis can fuzz multi-step sequences automatically?

## 5. Primary Sources

1. [OpenAPI Specification v3.1.0](https://spec.openapis.org/oas/v3.1.0.html)
2. [JSON Schema Overview](https://json-schema.org/overview/what-is-jsonschema)
3. [Schemathesis Repository](https://github.com/schemathesis/schemathesis)
4. [oasdiff Repository (OpenAPI Breaking-Change Detector)](https://github.com/tufin/oasdiff)
5. [Pact Contract Testing Documentation](https://docs.pact.io/)
   | Contract Gate | Recommended Default for ID | Trade-Off / Guardrail |
   | :--- | :--- | :--- |
   | Spec generation | Derive OpenAPI 3.1 from Rust serde types + commit generated spec to repo | CI fails if checked-in spec diverges from Rust types |
   | Breaking-change check | Run `oasdiff breaking` against `origin/main` spec in PR CI | Allows additive fields freely; flags breaking changes for explicit review/versioning |
   | Automated fuzzing | Run Schemathesis against an ephemeral local ID server in CI/nightly | Seed Hypothesis deterministically and assert zero `5xx` and 100% response-schema conformance |
   | TypeScript client sync | Generate TS types from the checked-in OpenAPI spec | Eliminates hand-duplicated Rust/TS DTO definitions |
